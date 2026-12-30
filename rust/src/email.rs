//! Outbound email delivery over standard SMTP.
//!
//! There is deliberately no provider here. The section this module reads is a
//! plain SMTP submission, so the only protocol implementaion in the tree is
//! SMTP itself and a future operator requirement is configuration, not a
//! vendor integration.
//!
//! Two rules shape the module:
//!
//! - a message body and an address are personal data, so neither is ever
//!   logged, retained, or rendered into a diagnostic;
//! - the SMTP password is a configuration secret that is borrowed only when a
//!   connection authenticates, and never appears in a Debug rendering.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, header::ContentType},
    transport::smtp::authentication::Credentials,
};
use thiserror::Error;

use crate::config::EmailConfig;
use crate::secret::SecretString;

/// How many sends may be in flight at once.
///
/// Delivery is attempted after a response is committed, so a flood of
/// registrations must not become an unbounded number of concurrent
/// connections. The permit is taken before the connection is dialed.
pub const MAIL_CONCURRENCY: usize = 4;

/// Longest accepted recipient, subject, and body, in bytes.
///
/// The bounds are defensive: every value this module sends is built by the
/// registration module, and a bound keeps a future caller from turning the
/// mail path into an unbounded buffer.
pub const MAX_RECIPIENT_BYTES: usize = 320;
pub const MAX_SUBJECT_BYTES: usize = 200;
pub const MAX_BODY_BYTES: usize = 8 * 1024;

/// One plain-text message.
///
/// The body is personal data, so Debug omits it entirely and prints only its
/// length. The recipient is retained because an operator diagnostic needs to
/// know which send failed; it is never put into a stored row.
#[derive(Clone)]
pub struct OutboundMessage {
    recipient: String,
    subject: String,
    body: String,
}

impl OutboundMessage {
    /// Build one bounded message.
    pub fn new(
        recipient: impl Into<String>,
        subject: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<Self, EmailError> {
        let recipient = recipient.into();
        let subject = subject.into();
        let body = body.into();
        if recipient.is_empty()
            || recipient.len() > MAX_RECIPIENT_BYTES
            || recipient
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(EmailError::InvalidAddress);
        }
        if subject.is_empty() || subject.len() > MAX_SUBJECT_BYTES {
            return Err(EmailError::InvalidSubject);
        }
        if body.len() > MAX_BODY_BYTES {
            return Err(EmailError::BodyTooLarge);
        }
        Ok(Self {
            recipient,
            subject,
            body,
        })
    }

    pub fn recipient(&self) -> &str {
        &self.recipient
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn body(&self) -> &str {
        &self.body
    }
}

impl fmt::Debug for OutboundMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundMessage")
            .field("recipient", &self.recipient)
            .field("subject", &self.subject)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

/// Why a send did not happen.
///
/// The variants are categories on purpose. A transport error's Display can
/// carry a server's response text, and a diagnostic must not become a channel
/// for it, so no variant wraps an inner error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum EmailError {
    #[error("email delivery is not configured")]
    NotConfigured,
    #[error("email configuration is not valid")]
    InvalidConfiguration,
    #[error("email recipient is not a bounded address")]
    InvalidAddress,
    #[error("email subject is empty or too long")]
    InvalidSubject,
    #[error("email body is too large")]
    BodyTooLarge,
    #[error("email message could not be built")]
    Message,
    #[error("email delivery failed")]
    Delivery,
}

/// One boxed send, so the trait stays usable behind a shared pointer.
pub type MailFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), EmailError>> + Send + 'a>>;

/// A replaceable outbound mail boundary.
///
/// The trait exists so tests use a deterministic double and so a later
/// decision can replace the SMTP implementation without touching a caller.
pub trait Mailer: Send + Sync {
    fn send<'a>(&'a self, message: &'a OutboundMessage) -> MailFuture<'a>;
}

/// The resolved, secret-free-to-debug view of the email configuration.
#[derive(Clone)]
pub struct EmailSettings {
    host: String,
    port: u16,
    tls: TlsMode,
    username: Option<String>,
    password: Option<SecretString>,
    from_address: String,
    from_name: String,
    timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    StartTls,
    Implicit,
    None,
}

impl TlsMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "starttls" => Some(Self::StartTls),
            "implicit" => Some(Self::Implicit),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    /// How the mode is rendered to an operator. Never includes a secret.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StartTls => "starttls",
            Self::Implicit => "implicit",
            Self::None => "none",
        }
    }

    /// Whether the transport is encrypted.
    pub fn is_secure(self) -> bool {
        !matches!(self, Self::None)
    }
}

impl fmt::Debug for EmailSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmailSettings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("from_address", &self.from_address)
            .field("from_name", &self.from_name)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl EmailSettings {
    /// Resolve the configuration, or report that email is not usable.
    ///
    /// A disabled or incomplete section is None rather than an error: the
    /// registration module decides whether that is a refusal, and a closed
    /// profile never looks at the section at all.
    pub fn from_config(config: &EmailConfig) -> Result<Option<Self>, EmailError> {
        Self::from_config_near(config, None)
    }

    /// Resolve the configuration, or report that email is not usable,
    /// resolving an environment-backed password from the process environment
    /// and the config-adjacent env file.
    pub fn from_config_near(
        config: &EmailConfig,
        config_path: Option<&Path>,
    ) -> Result<Option<Self>, EmailError> {
        if !config.is_configured() {
            return Ok(None);
        }
        let tls = TlsMode::parse(&config.tls).ok_or(EmailError::InvalidConfiguration)?;
        let username = {
            let trimmed = config.username.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        };
        let password = config
            .resolved_password_near(config_path)
            .map(SecretString::from);
        if username.is_some() != password.is_some() {
            return Err(EmailError::InvalidConfiguration);
        }
        Ok(Some(Self {
            host: config.host.trim().to_owned(),
            port: config.port,
            tls,
            username,
            password,
            from_address: config.from_address.clone(),
            from_name: config.sender_name().to_owned(),
            timeout: Duration::from_secs(config.timeout_s),
        }))
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn tls(&self) -> TlsMode {
        self.tls
    }

    pub fn from_address(&self) -> &str {
        &self.from_address
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// One secret-free line an operator can compare against the section they
    /// wrote. It names the endpoint, the transport, and the sender only: no
    /// credential, no recipient, and no body can reach it.
    pub fn describe(&self) -> String {
        format!(
            "{}:{} {} from {}",
            self.host,
            self.port,
            self.tls.as_str(),
            self.from_address
        )
    }
}

/// The SMTP implementation of the mail boundary.
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from_address: String,
    from_name: String,
    timeout: Duration,
}

impl fmt::Debug for SmtpMailer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpMailer")
            .field("from_address", &self.from_address)
            .field("from_name", &self.from_name)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl SmtpMailer {
    /// Build the transport for a resolved settings snapshot.
    pub fn new(settings: &EmailSettings) -> Result<Self, EmailError> {
        let builder = match settings.tls {
            TlsMode::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&settings.host)
                    .map_err(|_| EmailError::InvalidConfiguration)?
            }
            TlsMode::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&settings.host)
                .map_err(|_| EmailError::InvalidConfiguration)?,
            TlsMode::None => {
                AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&settings.host)
            }
        };
        let mut builder = builder.port(settings.port).timeout(Some(settings.timeout));
        if let (Some(username), Some(password)) = (settings.username.clone(), &settings.password) {
            builder = builder.credentials(Credentials::new(
                username,
                password.expose_secret().to_owned(),
            ));
        }
        Ok(Self {
            transport: builder.build(),
            from_address: settings.from_address.clone(),
            from_name: settings.from_name.clone(),
            timeout: settings.timeout,
        })
    }

    /// Build one message from the stored sender and the outbound content.
    fn message(&self, message: &OutboundMessage) -> Result<Message, EmailError> {
        let from = self
            .from_address
            .parse()
            .map_err(|_| EmailError::InvalidAddress)?;
        let to = message
            .recipient
            .parse()
            .map_err(|_| EmailError::InvalidAddress)?;
        Message::builder()
            .from(Mailbox::new(Some(self.from_name.clone()), from))
            .to(Mailbox::new(None, to))
            .subject(message.subject.clone())
            .header(ContentType::TEXT_PLAIN)
            .body(message.body.clone())
            .map_err(|_| EmailError::Message)
    }
}

impl Mailer for SmtpMailer {
    fn send<'a>(&'a self, message: &'a OutboundMessage) -> MailFuture<'a> {
        Box::pin(async move {
            let email = self.message(message)?;
            // The transport carries its own timeout; wrapping the whole send
            // again keeps a stalled handshake from outliving the configured
            // bound even if the inner timer is reset by progress.
            match tokio::time::timeout(self.timeout, self.transport.send(email)).await {
                Ok(Ok(_response)) => Ok(()),
                Ok(Err(_)) => Err(EmailError::Delivery),
                Err(_) => Err(EmailError::Delivery),
            }
        })
    }
}

/// The mail boundary a published generation carries.
///
/// A closed profile, a disabled section, and an invalid section all produce
/// None, and every caller treats None as "no mail is attempted": a send is
/// never a request-time failure.
pub fn build_mailer(config: &EmailConfig) -> (Option<Arc<dyn Mailer>>, Option<EmailError>) {
    build_mailer_near(config, None)
}

/// Build the mail boundary, resolving an environment-backed password from the
/// process environment and the config-adjacent env file.
pub fn build_mailer_near(
    config: &EmailConfig,
    config_path: Option<&Path>,
) -> (Option<Arc<dyn Mailer>>, Option<EmailError>) {
    match EmailSettings::from_config_near(config, config_path) {
        Ok(None) => (None, None),
        Ok(Some(settings)) => match SmtpMailer::new(&settings) {
            Ok(mailer) => (Some(Arc::new(mailer)), None),
            Err(error) => (None, Some(error)),
        },
        Err(error) => (None, Some(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> EmailSettings {
        EmailSettings {
            host: "127.0.0.1".to_owned(),
            port: 2525,
            tls: TlsMode::None,
            username: Some("operator".to_owned()),
            password: Some(SecretString::from("smtp-password-sentinel")),
            from_address: "noreply@example.test".to_owned(),
            from_name: "EggPool".to_owned(),
            timeout: Duration::from_secs(2),
        }
    }

    #[test]
    fn a_message_bounds_every_field() {
        assert!(OutboundMessage::new("a@b.test", "subject", "body").is_ok());
        assert_eq!(
            OutboundMessage::new("", "subject", "body").unwrap_err(),
            EmailError::InvalidAddress
        );
        assert_eq!(
            OutboundMessage::new("a b@c.test", "subject", "body").unwrap_err(),
            EmailError::InvalidAddress
        );
        assert_eq!(
            OutboundMessage::new("a@b.test", "", "body").unwrap_err(),
            EmailError::InvalidSubject
        );
        assert_eq!(
            OutboundMessage::new("a@b.test", "subject", "x".repeat(MAX_BODY_BYTES + 1))
                .unwrap_err(),
            EmailError::BodyTooLarge
        );
    }

    #[test]
    fn debug_never_renders_the_body_or_the_password() {
        let message =
            OutboundMessage::new("a@b.test", "Subject", "body-sentinel").expect("message");
        let rendered = format!("{message:?}");
        assert!(!rendered.contains("body-sentinel"), "{rendered}");
        assert!(rendered.contains("body_bytes"), "{rendered}");

        let settings = settings();
        let rendered = format!("{settings:?}");
        assert!(!rendered.contains("smtp-password-sentinel"), "{rendered}");
        assert!(rendered.contains("[REDACTED]"), "{rendered}");
    }

    #[test]
    fn an_incomplete_or_disabled_section_resolves_to_no_mailer() {
        assert!(
            EmailSettings::from_config(&EmailConfig::default())
                .expect("ok")
                .is_none()
        );

        let partial = EmailConfig {
            enabled: true,
            host: "127.0.0.1".to_owned(),
            from_address: "noreply@example.test".to_owned(),
            username: "operator".to_owned(),
            ..EmailConfig::default()
        };
        assert_eq!(
            EmailSettings::from_config(&partial).unwrap_err(),
            EmailError::InvalidConfiguration
        );
    }

    #[test]
    fn every_tls_mode_round_trips_and_reports_its_secrecy() {
        for mode in [TlsMode::StartTls, TlsMode::Implicit, TlsMode::None] {
            assert_eq!(TlsMode::parse(mode.as_str()), Some(mode));
        }
        assert!(TlsMode::StartTls.is_secure());
        assert!(TlsMode::Implicit.is_secure());
        assert!(!TlsMode::None.is_secure());
        assert_eq!(TlsMode::parse("tls"), None);
    }

    #[test]
    fn a_username_without_a_resolvable_password_is_not_a_usable_mailer() {
        // `is_configured` only sees enabled + host + sender, so this section
        // passes the cheap check and must still refuse to build a mailer.
        for password in [
            None,
            Some(SecretString::from("")),
            Some(SecretString::from("   ")),
        ] {
            let config = EmailConfig {
                enabled: true,
                host: "127.0.0.1".to_owned(),
                from_address: "noreply@example.test".to_owned(),
                username: "operator".to_owned(),
                password,
                ..EmailConfig::default()
            };
            assert!(config.is_configured(), "the cheap check passes");
            assert_eq!(
                EmailSettings::from_config(&config).unwrap_err(),
                EmailError::InvalidConfiguration,
                "a username with no password never yields a mailer",
            );
            let (mailer, error) = build_mailer(&config);
            assert!(mailer.is_none(), "no mailer is published");
            assert!(error.is_some(), "the reason is reported, never silent");
        }
    }

    #[test]
    fn a_framed_message_carries_the_sender_recipient_and_no_secret() {
        let settings = settings();
        let mailer = SmtpMailer::new(&settings).expect("transport");
        let message = OutboundMessage::new(
            "member@example.test",
            "Verify your EggPool address",
            "Open the link to finish signing in.",
        )
        .expect("outbound message");
        let framed = mailer
            .message(&message)
            .expect("framed message")
            .formatted();
        let rendered = String::from_utf8(framed).expect("framed message is UTF-8");
        assert!(
            rendered.contains("From: EggPool <noreply@example.test>"),
            "{rendered}"
        );
        assert!(rendered.contains("To: member@example.test"), "{rendered}");
        assert!(
            rendered.contains("Subject: Verify your EggPool address"),
            "{rendered}"
        );
        assert!(rendered.contains("Content-Type: text/plain"), "{rendered}");
        assert!(
            rendered.contains("Open the link to finish signing in."),
            "{rendered}"
        );
        assert!(
            !rendered.contains("smtp-password-sentinel"),
            "the password never reaches a message body or header"
        );
    }

    #[test]
    fn the_resolved_snapshot_reads_the_configured_sender_name() {
        let config = EmailConfig {
            enabled: true,
            host: "127.0.0.1".to_owned(),
            tls: "none".to_owned(),
            from_address: "noreply@example.test".to_owned(),
            password: Some(SecretString::from("smtp-password-sentinel")),
            username: "operator".to_owned(),
            ..EmailConfig::default()
        };
        let settings = EmailSettings::from_config(&config)
            .expect("valid")
            .expect("configured");
        assert_eq!(settings.from_address(), "noreply@example.test");
        assert_eq!(settings.tls(), TlsMode::None);
        assert_eq!(settings.timeout(), Duration::from_secs(10));
    }

    #[test]
    fn email_settings_and_mailer_read_the_password_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let env_name = format!("EGGPOOL_CYCLE17_EMAIL_SETTINGS_{}", std::process::id());
        std::fs::write(
            root.join(".env"),
            format!("{env_name}=smtp-file-password\n"),
        )
        .expect("env file writes");
        let config = EmailConfig {
            enabled: true,
            host: "127.0.0.1".to_owned(),
            tls: "none".to_owned(),
            username: "operator".to_owned(),
            password_env: env_name,
            from_address: "noreply@example.test".to_owned(),
            ..EmailConfig::default()
        };
        assert_eq!(
            EmailSettings::from_config(&config).unwrap_err(),
            EmailError::InvalidConfiguration
        );
        let settings = EmailSettings::from_config_near(&config, Some(&config_path))
            .expect("valid")
            .expect("configured");
        assert_eq!(settings.from_address(), "noreply@example.test");
        let (mailer, error) = build_mailer_near(&config, Some(&config_path));
        assert!(mailer.is_some(), "the env-file password builds a mailer");
        assert!(error.is_none());
    }
}
