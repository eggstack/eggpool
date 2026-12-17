//! The outbound mail boundary against a real SMTP conversation.
//!
//! The registration tests inject an in-memory mailer double, so nothing in the
//! suite ever proved that the production mailer can complete a conversation:
//! greeting, EHLO, AUTH, envelope, DATA, and the terminal QUIT. This target
//! runs that conversation against a loopback fixture, so the mail path is
//! exercised end to end with no network, no container, and no real credential.
//!
//! The fixture is deliberately scriptable: it can withhold the greeting,
//! refuse to advertise AUTH, or reject a recipient, so the failure paths are
//! driven by a server that actually says no rather than by a stubbed result.

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use eggpool::{
    Config,
    email::{EmailError, EmailSettings, Mailer, OutboundMessage, SmtpMailer},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};

/// The envelope and header sender the fixture configuration names.
const SENDER: &str = "noreply@example.test";
/// The recipient one send is addressed to.
const RECIPIENT: &str = "member@example.test";
/// The SMTP username in the fixture configuration.
const USERNAME: &str = "operator";
/// The SMTP password in the fixture configuration. A sentinel, not a
/// credential: the assertions below show it crosses the wire only inside the
/// encoded AUTH payload and never in a message header or body.
const PASSWORD: &str = "smtp-password-sentinel";
/// The subject the outbound message carries.
const SUBJECT: &str = "Verify your EggPool address";
/// The body the outbound message carries.
const BODY: &str = "Open the loopback link to finish signing in.";

/// How long the fixture may wait for the client before the test fails. This
/// bounds the join, so a client that never finishes reports instead of hanging
/// the suite.
const FIXTURE_BOUND: Duration = Duration::from_secs(10);

/// The behaviours a test needs the server to show.
#[derive(Clone, Copy)]
struct Script {
    /// Whether EHLO advertises AUTH PLAIN LOGIN.
    advertise_auth: bool,
    /// Whether the server greets at all. A false value accepts the socket and
    /// stays silent, so only the client's configured timeout can end it.
    greet: bool,
    /// The RCPT TO reply, so one test can refuse the recipient.
    recipient_reply: &'static str,
}

impl Script {
    /// A server that behaves like a local submission relay.
    const fn accepting() -> Self {
        Self {
            advertise_auth: true,
            greet: true,
            recipient_reply: "250 2.1.5 Ok\r\n",
        }
    }
}

/// What the fixture saw.
///
/// A test asserts the conversation rather than trusting that a send returned
/// Ok, so a client that skipped authentication or addressed the wrong envelope
/// is visible here.
#[derive(Clone, Default)]
struct Transcript {
    /// Every command line, including the AUTH payload.
    commands: Arc<Mutex<Vec<String>>>,
    /// Every DATA line, in order.
    body: Arc<Mutex<Vec<String>>>,
}

impl Transcript {
    fn record_command(&self, line: &str) {
        self.commands
            .lock()
            .expect("transcript lock")
            .push(line.to_owned());
    }

    fn record_body(&self, line: &str) {
        self.body
            .lock()
            .expect("transcript lock")
            .push(line.to_owned());
    }

    fn commands(&self) -> Vec<String> {
        self.commands.lock().expect("transcript lock").clone()
    }

    /// The first word of each command, uppercased, so a test can assert the
    /// shape of the exchange without repeating the arguments.
    fn verbs(&self) -> Vec<String> {
        self.commands()
            .iter()
            .map(|line| {
                line.split(' ')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase()
            })
            .collect()
    }

    fn body(&self) -> String {
        self.body.lock().expect("transcript lock").join("\n")
    }
}

/// One loopback SMTP conversation, scripted in advance.
struct Fixture {
    address: SocketAddr,
    transcript: Transcript,
    server: JoinHandle<()>,
}

impl Fixture {
    async fn start(script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("loopback SMTP listener");
        let address = listener.local_addr().expect("bound address");
        let transcript = Transcript::default();
        let state = transcript.clone();
        let server = tokio::spawn(async move {
            let (stream, _peer) = listener.accept().await.expect("one client connection");
            let _ = serve(stream, script, state).await;
        });
        Self {
            address,
            transcript,
            server,
        }
    }

    /// Resolve the mailer the way a published generation does, from the
    /// document an operator writes for this fixture's port.
    fn settings(&self, timeout_s: u64) -> EmailSettings {
        settings_for(self.address.port(), timeout_s)
    }

    /// Join the scripted conversation and hand back what it saw.
    async fn conversation(self) -> Transcript {
        timeout(FIXTURE_BOUND, self.server)
            .await
            .expect("the scripted conversation ends")
            .expect("the fixture does not panic");
        self.transcript
    }
}

/// Resolve settings through the real configuration path.
///
/// The document is the loopback-only form the validator accepts: TLS none is
/// allowed exactly on a loopback host, and the username and password are set
/// together, so this is the same shape an operator would enable for a local
/// submission relay.
fn settings_for(port: u16, timeout_s: u64) -> EmailSettings {
    let document = format!(
        "[deployment]\nprofile = \"local\"\n\n\
         [server]\nhost = \"127.0.0.1\"\nport = 11300\n\n\
         [database]\npath = \"usage.sqlite3\"\n\n\
         [email]\nenabled = true\nhost = \"127.0.0.1\"\nport = {port}\ntls = \"none\"\n\
         username = \"{USERNAME}\"\npassword = \"{PASSWORD}\"\n\
         from_address = \"{SENDER}\"\nfrom_name = \"EggPool\"\ntimeout_s = {timeout_s}\n"
    );
    let config = Config::from_toml_bytes("smtp-fixture.toml", document.as_bytes())
        .expect("the loopback email section is valid");
    EmailSettings::from_config(&config.email)
        .expect("the section resolves")
        .expect("enabled and complete")
}

fn message() -> OutboundMessage {
    OutboundMessage::new(RECIPIENT, SUBJECT, BODY).expect("bounded outbound message")
}

/// Run one scripted SMTP conversation with the single connected client.
async fn serve(stream: TcpStream, script: Script, transcript: Transcript) -> std::io::Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    if !script.greet {
        // Accept and stay silent. Nothing is sent, so the client's own timeout
        // is the only thing that can end this conversation.
        let mut sink = [0_u8; 128];
        while reader.read(&mut sink).await? > 0 {}
        return Ok(());
    }
    write_half
        .write_all(b"220 fixture.test ESMTP loopback\r\n")
        .await?;
    write_half.flush().await?;
    let mut in_data = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 {
            // The client closed without QUIT.
            return Ok(());
        }
        let command = line.trim_end_matches(['\r', '\n']).to_owned();
        if in_data {
            if command == "." {
                in_data = false;
                write_half
                    .write_all(b"250 2.0.0 Ok: queued as fixture\r\n")
                    .await?;
                write_half.flush().await?;
                continue;
            }
            transcript.record_body(&command);
            continue;
        }
        transcript.record_command(&command);
        let upper = command.to_ascii_uppercase();
        if upper.starts_with("EHLO") {
            let reply = if script.advertise_auth {
                "250-fixture.test\r\n250-AUTH PLAIN LOGIN\r\n250 OK\r\n"
            } else {
                "250-fixture.test\r\n250 OK\r\n"
            };
            write_half.write_all(reply.as_bytes()).await?;
        } else if upper.starts_with("HELO") {
            write_half.write_all(b"250 fixture.test\r\n").await?;
        } else if upper.starts_with("AUTH PLAIN") {
            write_half
                .write_all(b"235 2.7.0 Authentication successful\r\n")
                .await?;
        } else if upper.starts_with("MAIL FROM") {
            write_half.write_all(b"250 2.1.0 Ok\r\n").await?;
        } else if upper.starts_with("RCPT TO") {
            write_half
                .write_all(script.recipient_reply.as_bytes())
                .await?;
        } else if upper == "DATA" {
            in_data = true;
            write_half
                .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                .await?;
        } else if upper == "QUIT" {
            write_half.write_all(b"221 2.0.0 Bye\r\n").await?;
            write_half.flush().await?;
            return Ok(());
        } else if upper == "RSET" || upper == "NOOP" {
            write_half.write_all(b"250 OK\r\n").await?;
        } else {
            write_half
                .write_all(b"500 5.5.2 Command unrecognized\r\n")
                .await?;
        }
        write_half.flush().await?;
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_configured_mailer_authenticates_and_delivers_over_loopback_smtp() {
    let fixture = Fixture::start(Script::accepting()).await;
    let settings = fixture.settings(10);
    assert_eq!(settings.host(), "127.0.0.1");
    assert_eq!(settings.port(), fixture.address.port());
    assert_eq!(settings.from_address(), SENDER);

    let mailer = SmtpMailer::new(&settings).expect("the transport builds without dialing");
    mailer
        .send(&message())
        .await
        .expect("the loopback conversation completes");

    let transcript = fixture.conversation().await;
    let commands = transcript.commands();
    let verbs = transcript.verbs();

    assert_eq!(
        verbs.first().map(String::as_str),
        Some("EHLO"),
        "the conversation opens with EHLO"
    );
    assert_eq!(verbs.last().map(String::as_str), Some("QUIT"));

    let expected_auth = STANDARD.encode(format!("\u{0}{USERNAME}\u{0}{PASSWORD}"));
    let auth = commands
        .iter()
        .find(|line| line.starts_with("AUTH "))
        .expect("one AUTH exchange");
    assert_eq!(
        auth,
        &format!("AUTH PLAIN {expected_auth}"),
        "the credential arrives once, in the RFC 4616 PLAIN form"
    );
    assert!(
        !commands.iter().any(|line| line.contains(PASSWORD)),
        "the plaintext password never crosses the wire"
    );

    let mail_from = commands
        .iter()
        .find(|line| line.starts_with("MAIL FROM:"))
        .expect("an envelope sender");
    assert!(
        mail_from.starts_with(&format!("MAIL FROM:<{SENDER}>")),
        "{mail_from}"
    );
    let recipient = commands
        .iter()
        .find(|line| line.starts_with("RCPT TO:"))
        .expect("an envelope recipient");
    assert!(
        recipient.starts_with(&format!("RCPT TO:<{RECIPIENT}>")),
        "{recipient}"
    );

    let body = transcript.body();
    assert!(
        body.contains(&format!("From: EggPool <{SENDER}>")),
        "{body}"
    );
    assert!(body.contains(&format!("To: {RECIPIENT}")), "{body}");
    assert!(body.contains(&format!("Subject: {SUBJECT}")), "{body}");
    assert!(body.contains("Content-Type: text/plain"), "{body}");
    assert!(body.contains(BODY), "{body}");
    assert!(
        !body.contains(PASSWORD),
        "the password never reaches a message header or body"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_without_auth_fails_closed_instead_of_sending_unauthenticated() {
    let fixture = Fixture::start(Script {
        advertise_auth: false,
        ..Script::accepting()
    })
    .await;
    let settings = fixture.settings(10);
    let mailer = SmtpMailer::new(&settings).expect("the transport builds without dialing");

    assert_eq!(
        mailer.send(&message()).await,
        Err(EmailError::Delivery),
        "a section that carries a credential is never used unauthenticated"
    );

    let transcript = fixture.conversation().await;
    let verbs = transcript.verbs();
    assert_eq!(verbs.first().map(String::as_str), Some("EHLO"));
    assert!(
        !verbs.iter().any(|verb| verb == "MAIL"),
        "no envelope is opened when authentication is impossible"
    );
    assert!(
        transcript.body().is_empty(),
        "no message content reaches a server that refused the credential"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_refused_recipient_is_a_delivery_failure_and_the_body_is_not_sent() {
    let fixture = Fixture::start(Script {
        recipient_reply: "550 5.1.1 No such recipient here\r\n",
        ..Script::accepting()
    })
    .await;
    let settings = fixture.settings(10);
    let mailer = SmtpMailer::new(&settings).expect("the transport builds without dialing");

    assert_eq!(mailer.send(&message()).await, Err(EmailError::Delivery));

    let transcript = fixture.conversation().await;
    assert!(
        transcript.verbs().iter().any(|verb| verb == "RCPT"),
        "the refusal happened at the recipient, not earlier"
    );
    assert!(
        !transcript.verbs().iter().any(|verb| verb == "DATA"),
        "the body is never offered to a refused recipient"
    );
    assert!(
        transcript.body().is_empty(),
        "the recipient rejection is not answered with content"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_silent_server_reaches_the_configured_timeout_as_a_delivery_failure() {
    let fixture = Fixture::start(Script {
        greet: false,
        ..Script::accepting()
    })
    .await;
    let settings = fixture.settings(1);
    assert_eq!(settings.timeout(), Duration::from_secs(1));
    let mailer = SmtpMailer::new(&settings).expect("the transport builds without dialing");

    let started = Instant::now();
    assert_eq!(mailer.send(&message()).await, Err(EmailError::Delivery));
    assert!(
        started.elapsed() < FIXTURE_BOUND,
        "a stalled server is bounded by the configured timeout"
    );

    let transcript = fixture.conversation().await;
    assert!(
        transcript.commands().len() <= 1,
        "nothing beyond the opening command is sent to a server that never greeted"
    );
    assert!(transcript.body().is_empty());
}
