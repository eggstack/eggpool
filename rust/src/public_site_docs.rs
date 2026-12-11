//! Code-owned public documentation for the inference gateway.
//!
//! The fixed text is compiled into the binary so the renderer can publish stable guidance without storing or exposing operator-editable pages.

/// One renderable block of a documentation section.
///
/// Each variant keeps the renderer's input plain and bounded in shape, so public guidance needs no markup parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocBlock {
    /// A single plain-text paragraph, so prose stays separate from structured content.
    Paragraph(&'static str),
    /// A bulleted list of short items, so discrete choices remain easy to scan.
    List(&'static [&'static str]),
    /// A verbatim code block, so commands can be copied without changing their syntax.
    Code(&'static str),
    /// A two-column fact table, so lookup details stay compact and consistent.
    Facts(&'static [(&'static str, &'static str)]),
}

/// One section of a documentation topic.
///
/// Sections give related blocks a stable heading and order, so each topic remains navigable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocSection {
    /// The section heading, which tells readers what its blocks explain.
    pub heading: &'static str,
    /// The blocks in render order, which keep each explanation together.
    pub blocks: &'static [DocBlock],
}

/// One documentation topic.
///
/// A topic binds a stable route and index summary to its content, so readers and navigation use the same vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocTopic {
    /// The fixed slug and final path segment, which keeps topic routes stable.
    pub slug: &'static str,
    /// The topic title, which labels its documentation page.
    pub title: &'static str,
    /// One sentence for the documentation index, which helps readers choose a topic.
    pub summary: &'static str,
    /// The ordered sections, which form the topic page content.
    pub sections: &'static [DocSection],
}

/// The fixed topic vocabulary, in navigation order.
///
/// Keeping the public topic set compiled and ordered prevents the documentation routes from becoming an editable content system.
pub const DOC_TOPICS: [DocTopic; 6] = [
    DocTopic {
        slug: "quickstart",
        title: "Endpoint quickstart",
        summary: "Send an authenticated request and check which gateway endpoints are available.",
        sections: &[
            DocSection {
                heading: "Set the endpoint",
                blocks: &[DocBlock::Paragraph(
                    "These examples use this instance's base URL. Replace it with the base URL of whichever instance you call.",
                )],
            },
            DocSection {
                heading: "Send a request",
                blocks: &[DocBlock::Code(
                    "curl {origin}/v1/chat/completions \\\n  -H \"Authorization: Bearer $EGGPOOL_API_KEY\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\"model\":\"<model-id>\",\"messages\":[{\"role\":\"user\",\"content\":\"Hello\"}]}'",
                )],
            },
            DocSection {
                heading: "Choose a credential header",
                blocks: &[DocBlock::Paragraph(
                    "Send either Authorization: Bearer $EGGPOOL_API_KEY or x-api-key: $EGGPOOL_API_KEY with inference requests. The Bearer scheme token is case-insensitive.",
                )],
            },
            DocSection {
                heading: "Check access",
                blocks: &[
                    DocBlock::Facts(&[
                        (
                            "GET /v1/models",
                            "Requires a credential and returns an API-compatible model list.",
                        ),
                        (
                            "GET /v1/healthz",
                            "Liveness check; no credential is required.",
                        ),
                        (
                            "GET /v1/readyz",
                            "Readiness check; no credential is required.",
                        ),
                    ]),
                    DocBlock::Paragraph(
                        "Only the liveness and readiness endpoints are credential-free.",
                    ),
                ],
            },
        ],
    },
    DocTopic {
        slug: "api",
        title: "API reference",
        summary: "Choose an endpoint, send its required request shape, and interpret gateway status codes.",
        sections: &[
            DocSection {
                heading: "Available endpoints",
                blocks: &[DocBlock::Facts(&[
                    (
                        "POST /v1/chat/completions",
                        "Chat Completions; set stream to true for an SSE stream.",
                    ),
                    (
                        "POST /v1/responses",
                        "Responses requests; stateless only, with background set to true unsupported and refused.",
                    ),
                    ("POST /v1/messages", "Messages requests."),
                    ("POST /v1/embeddings", "Embedding requests."),
                    (
                        "POST /v1/responses/compact",
                        "A bounded compaction operation, not an alias of /v1/responses.",
                    ),
                    (
                        "GET /v1/models",
                        "An authenticated model list with object=list and data entries.",
                    ),
                    ("GET /v1/healthz", "Liveness; no credential is required."),
                    ("GET /v1/readyz", "Readiness; no credential is required."),
                ])],
            },
            DocSection {
                heading: "Call the Responses endpoint",
                blocks: &[
                    DocBlock::Paragraph(
                        "The Responses endpoint is stateless only; background: true is not supported and is refused.",
                    ),
                    DocBlock::Code(
                        "curl {origin}/v1/responses \\\n  -H \"Authorization: Bearer $EGGPOOL_API_KEY\" \\\n  -H \"Content-Type: application/json\" \\\n  -d '{\"model\":\"<model-id>\",\"input\":\"Summarize this text.\"}'",
                    ),
                ],
            },
            DocSection {
                heading: "Use credentials and inspect models",
                blocks: &[
                    DocBlock::Facts(&[
                        (
                            "Authorization: Bearer $EGGPOOL_API_KEY",
                            "Accepted; the Bearer scheme token is case-insensitive.",
                        ),
                        (
                            "x-api-key: $EGGPOOL_API_KEY",
                            "Accepted as an alternate credential header.",
                        ),
                        (
                            "Member model list",
                            "Shows only models allowed by that member's authorization policy.",
                        ),
                        (
                            "Operator model list",
                            "Shows the instance's discovered model ids.",
                        ),
                    ]),
                    DocBlock::Paragraph(
                        "A missing model is a 400 request error, not a missing-model 404.",
                    ),
                ],
            },
            DocSection {
                heading: "Status codes",
                blocks: &[DocBlock::Facts(&[
                    (
                        "400",
                        "Invalid JSON, a missing model, an invalid stream flag, or an admission refusal.",
                    ),
                    (
                        "401",
                        "The principal changed during the request because credential rotation invalidated the session.",
                    ),
                    (
                        "402",
                        "Insufficient funds under funded accounting; add balance and retry.",
                    ),
                    ("403", "The model is not authorized for this principal."),
                    ("409", "A publication conflict."),
                    ("413", "The request body exceeded the configured limit."),
                    ("429", "A budget or rate limit was exceeded."),
                    (
                        "501",
                        "The endpoint exists, but no eligible upstream surface advertises the required capability, such as compaction or embeddings.",
                    ),
                    (
                        "503",
                        "No eligible route, or the routing policy is unavailable.",
                    ),
                    ("500", "An internal failure."),
                ])],
            },
        ],
    },
    DocTopic {
        slug: "clients",
        title: "Client setup",
        summary: "Copy a client configuration this instance renders for you.",
        sections: &[
            DocSection {
                heading: "Copy a client configuration",
                blocks: &[
                    DocBlock::Paragraph(
                        "This instance renders a client configuration for you. Sign in and open Client setup at /my-account/clients; the configuration names this instance's public address, the models your own account may call, and the environment variable your own key belongs in.",
                    ),
                    DocBlock::Paragraph(
                        "The server never shows your key, because it does not hold it. Store your key in the environment that launches your client as EGGPOOL_API_KEY, and paste it where the configuration names that variable.",
                    ),
                ],
            },
            DocSection {
                heading: "Supported clients",
                blocks: &[DocBlock::List(&[
                    "opencode",
                    "claude-code",
                    "aider",
                    "codex",
                    "qwen-code",
                    "kilo",
                    "continue",
                    "cline",
                    "roo-code",
                    "goose",
                    "openhands",
                ])],
            },
            DocSection {
                heading: "The operator's own command",
                blocks: &[
                    DocBlock::Paragraph(
                        "The instance operator writes a client configuration from the command line, against the operator's own configuration file and the operator's own key. That path belongs to the operator, not to a member.",
                    ),
                    DocBlock::Code("eggpool configsetup opencode"),
                    DocBlock::Paragraph(
                        "The operator may also export a read-only remote setup view for codex or opencode; it never mutates a client configuration.",
                    ),
                    DocBlock::Code("eggpool configremote codex"),
                ],
            },
            DocSection {
                heading: "The operator's flags",
                blocks: &[DocBlock::Facts(&[
                    ("--base-url", "Set the gateway base URL."),
                    (
                        "--model",
                        "Select the model id to place in the configuration.",
                    ),
                    ("--output", "Choose an output destination."),
                    ("--write", "Write the generated configuration."),
                    ("--force", "Allow an overwrite where supported."),
                    ("--print-secret", "Print the secret where supported."),
                    ("--no-clipboard", "Do not copy the result to the clipboard."),
                ])],
            },
        ],
    },
    DocTopic {
        slug: "models",
        title: "Models and routing",
        summary: "Discover authorized model ids and understand how each request is routed.",
        sections: &[
            DocSection {
                heading: "Discover model ids",
                blocks: &[
                    DocBlock::Paragraph(
                        "GET /v1/models requires a credential and returns an model list with object set to list and entries in data.",
                    ),
                    DocBlock::Code(
                        "curl {origin}/v1/models \\\n  -H \"Authorization: Bearer $EGGPOOL_API_KEY\"",
                    ),
                ],
            },
            DocSection {
                heading: "Understand visibility",
                blocks: &[DocBlock::Facts(&[
                    (
                        "Member",
                        "Sees only model ids allowed by the member's own authorization policy.",
                    ),
                    ("Operator", "Sees the instance's discovered model ids."),
                    (
                        "Unauthorized model",
                        "A request for a model the principal cannot use returns 403.",
                    ),
                ])],
            },
            DocSection {
                heading: "Understand routing",
                blocks: &[
                    DocBlock::Paragraph(
                        "Selection is deterministic and load-based, never cost-based. A virtual model (selector) resolves before provider and account routing.",
                    ),
                    DocBlock::Paragraph(
                        "A request is not reselected after it has been submitted, so retrying is a new request rather than a continuation of routing.",
                    ),
                ],
            },
        ],
    },
    DocTopic {
        slug: "limits",
        title: "Plans and limits",
        summary: "Check the plan, member ceilings, budget windows, and public reporting rules that apply.",
        sections: &[
            DocSection {
                heading: "Plan and member ceilings",
                blocks: &[DocBlock::Facts(&[
                    ("Plan", "Bundles model access and limits."),
                    (
                        "Requests per minute",
                        "A member's own ceiling is set by their member class.",
                    ),
                    (
                        "Concurrency",
                        "A member's own ceiling is set by their member class.",
                    ),
                    (
                        "Requested tokens per second",
                        "A member's own ceiling is set by their member class.",
                    ),
                ])],
            },
            DocSection {
                heading: "Budget windows",
                blocks: &[DocBlock::Facts(&[
                    (
                        "day",
                        "May be session-anchored or calendar-anchored; resets on its own anchor.",
                    ),
                    (
                        "five-hour",
                        "May be session-anchored or calendar-anchored; resets on its own anchor.",
                    ),
                    (
                        "week",
                        "May be session-anchored or calendar-anchored; resets on its own anchor.",
                    ),
                    (
                        "month",
                        "May be session-anchored or calendar-anchored; resets on its own anchor.",
                    ),
                    ("Exceeded budget or rate limit", "The request receives 429."),
                ])],
            },
            DocSection {
                heading: "Public statistics and pricing",
                blocks: &[DocBlock::Facts(&[
                    (
                        "Statistics window",
                        "A trailing period the visitor selects from a fixed set.",
                    ),
                    (
                        "Statistics switch",
                        "Off by default; an operator must turn publication on.",
                    ),
                    (
                        "Published figures",
                        "Aggregate totals, per-model rows, and the disclosed member, provider, geography, author, and benchmark figures.",
                    ),
                    (
                        "Never published",
                        "Provider id, account name, cost, and request identity.",
                    ),
                    ("Read budget", "A per-IP budget returns 429 when exhausted."),
                    ("Pricing page", "Lists published prices."),
                    (
                        "Published price",
                        "A published price is never an amount owed or an invoice.",
                    ),
                ])],
            },
        ],
    },
    DocTopic {
        slug: "troubleshooting",
        title: "Troubleshooting",
        summary: "Use the returned status and the readiness checks to choose a concrete next step.",
        sections: &[
            DocSection {
                heading: "Request and authorization errors",
                blocks: &[DocBlock::Facts(&[
                    (
                        "400",
                        "Check JSON syntax, provide a model, use a valid stream flag, and review any admission refusal.",
                    ),
                    (
                        "401",
                        "The principal changed during the request after credential rotation invalidated the session.",
                    ),
                    (
                        "403",
                        "Choose a model allowed by this principal's authorization policy.",
                    ),
                    (
                        "413",
                        "Reduce the request body to fit the configured limit.",
                    ),
                ])],
            },
            DocSection {
                heading: "Budget, route, and capability errors",
                blocks: &[DocBlock::Facts(&[
                    ("402", "Under funded accounting, add balance and retry."),
                    (
                        "429",
                        "Wait for the applicable budget or rate limit to permit another request.",
                    ),
                    (
                        "501",
                        "The endpoint exists, but no eligible upstream surface advertises the required capability, such as compaction or embeddings.",
                    ),
                    (
                        "503",
                        "No eligible route is available, or the routing policy is unavailable.",
                    ),
                    (
                        "409",
                        "Resolve the publication conflict before retrying the operation.",
                    ),
                ])],
            },
            DocSection {
                heading: "Check service state",
                blocks: &[DocBlock::Facts(&[
                    (
                        "GET /v1/healthz",
                        "Checks liveness and requires no credential.",
                    ),
                    (
                        "GET /v1/readyz",
                        "Checks readiness and requires no credential.",
                    ),
                    (
                        "500",
                        "An internal failure occurred; record the status and retry only when appropriate.",
                    ),
                    (
                        "Missing model",
                        "This is a 400 request error; correct the model field rather than treating it as a missing-model 404.",
                    ),
                ])],
            },
        ],
    },
];

static DOC_TOPIC_STORAGE: [DocTopic; 6] = DOC_TOPICS;

/// The documentation index page title.
///
/// This title names the fixed documentation index so its route has a clear page heading.
pub const DOC_INDEX_TITLE: &str = "Gateway documentation";

/// The documentation index page summary.
///
/// This sentence introduces the fixed topic list so readers can choose the guidance they need.
pub const DOC_INDEX_SUMMARY: &str = "Choose a topic for request setup, client configuration, model routing, limits, or troubleshooting.";

/// Look up one topic by its slug.
///
/// Returning a borrowed topic avoids allocation and keeps route resolution tied to the fixed vocabulary.
pub fn topic(slug: &str) -> Option<&'static DocTopic> {
    DOC_TOPIC_STORAGE.iter().find(|topic| topic.slug == slug)
}

/// The public path of one topic.
///
/// Returning a static path avoids allocation and prevents unknown slugs from creating routes.
pub fn topic_path(slug: &str) -> Option<&'static str> {
    match slug {
        "quickstart" => Some("/site/docs/quickstart"),
        "api" => Some("/site/docs/api"),
        "clients" => Some("/site/docs/clients"),
        "models" => Some("/site/docs/models"),
        "limits" => Some("/site/docs/limits"),
        "troubleshooting" => Some("/site/docs/troubleshooting"),
        _ => None,
    }
}

/// The token the renderer replaces with this instance's declared origin.
///
/// An example that names a host must name the reader's host or none at all,
/// so the compiled text carries this token wherever a host belongs and never a
/// domain of its own. The token is the only place a host can appear, which is
/// why one substitution is enough to make every topic instance-aware.
pub const DOC_ORIGIN_TOKEN: &str = "{origin}";

/// Substitute the declared origin into one piece of documentation text.
///
/// An instance that declared no origin keeps the token, which reads as the
/// stand-in it is; inventing a host there would publish an address that
/// belongs to nobody. The substitution is textual and total, so a code example
/// stays verbatim and copyable once the origin is known.
#[must_use]
pub fn with_origin(text: &str, origin: Option<&str>) -> String {
    match origin {
        Some(origin) => text.replace(DOC_ORIGIN_TOKEN, origin),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{DOC_ORIGIN_TOKEN, DOC_TOPICS, DocBlock, topic, topic_path, with_origin};

    #[test]
    fn every_topic_has_a_title_summary_and_section() {
        for topic in &DOC_TOPICS {
            assert!(
                !topic.title.trim().is_empty(),
                "topic title must not be empty: {}",
                topic.slug
            );
            assert!(
                !topic.summary.trim().is_empty(),
                "topic summary must not be empty: {}",
                topic.slug
            );
            assert!(
                !topic.sections.is_empty(),
                "topic must have at least one section: {}",
                topic.slug
            );
        }
    }

    #[test]
    fn every_section_has_a_heading_and_block() {
        for topic in &DOC_TOPICS {
            for section in topic.sections {
                assert!(
                    !section.heading.trim().is_empty(),
                    "section heading must not be empty in topic {}",
                    topic.slug
                );
                assert!(
                    !section.blocks.is_empty(),
                    "section must have at least one block in topic {}",
                    topic.slug
                );
            }
        }
    }

    #[test]
    fn topic_slugs_are_unique_and_match_the_fixed_vocabulary_in_order() {
        let slugs: Vec<&str> = DOC_TOPICS.iter().map(|topic| topic.slug).collect();
        assert_eq!(
            slugs,
            vec![
                "quickstart",
                "api",
                "clients",
                "models",
                "limits",
                "troubleshooting"
            ],
            "documentation topic slugs must match the required navigation order",
        );
        for (index, slug) in slugs.iter().enumerate() {
            assert!(
                !slugs[..index].contains(slug),
                "documentation topic slugs must be unique: {slug}",
            );
        }
    }

    #[test]
    fn topic_resolves_known_slugs_and_rejects_unknown_slugs() {
        let found = topic("quickstart").expect("the quickstart topic must resolve");
        assert_eq!(
            found.slug, "quickstart",
            "topic lookup must return the requested slug"
        );
        assert!(
            topic("unknown").is_none(),
            "topic lookup must reject an unknown slug"
        );
    }

    /// A documentation title must never repeat a stored page title.
    ///
    /// The stored pages and the documentation topics are two vocabularies a
    /// visitor sees on one screen, so a shared name would give two different
    /// destinations one label.
    #[test]
    fn a_documentation_title_never_repeats_a_stored_page_title() {
        for topic in &DOC_TOPICS {
            for &slug in crate::public_site_content::PAGE_SLUGS.iter() {
                let stored = crate::public_site_content::default_page(slug)
                    .expect("every stored slug must have an embedded default page");
                assert_ne!(
                    topic.title, stored.title,
                    "the documentation topic title {:?} must not repeat the stored page title of {slug:?}",
                    topic.title
                );
            }
        }
    }

    #[test]
    fn topic_path_returns_a_static_path_for_known_slugs_only() {
        assert_eq!(
            topic_path("quickstart"),
            Some("/site/docs/quickstart"),
            "known topic path must use the public docs prefix and slug",
        );
        assert!(
            topic_path("unknown").is_none(),
            "unknown topic must not produce a public path"
        );
    }

    /// Every compiled string one block carries, in render order.
    fn block_texts(block: &DocBlock) -> Vec<&'static str> {
        match block {
            DocBlock::Paragraph(text) => vec![*text],
            DocBlock::List(items) => items.to_vec(),
            DocBlock::Code(code) => vec![*code],
            DocBlock::Facts(facts) => facts
                .iter()
                .flat_map(|&(label, value)| [label, value])
                .collect(),
        }
    }

    /// No topic names a host of its own.
    ///
    /// The reader's origin is the only host a page may name, and the compiled
    /// text reaches it through one token. A literal host in the source would be
    /// some other instance's address published by every instance.
    #[test]
    fn no_topic_names_a_host_of_its_own() {
        for topic in &DOC_TOPICS {
            for section in topic.sections {
                for block in section.blocks {
                    for text in block_texts(block) {
                        assert!(
                            !text.contains("http://") && !text.contains("https://"),
                            "{} names a literal host: {text}",
                            topic.slug
                        );
                    }
                }
            }
        }
    }

    /// The token is what an example uses where a host belongs.
    ///
    /// Every curl example in the fixed vocabulary names a base URL, so the
    /// substitution must have something to replace or the topics would publish
    /// commands a reader cannot run.
    #[test]
    fn every_curl_example_names_the_origin_token() {
        for topic in &DOC_TOPICS {
            for section in topic.sections {
                for block in section.blocks {
                    let DocBlock::Code(code) = block else {
                        continue;
                    };
                    if code.contains("curl ") {
                        assert!(
                            code.contains(DOC_ORIGIN_TOKEN),
                            "a {} example names no origin: {code}",
                            topic.slug
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn origin_substitution_names_the_declared_origin_or_keeps_the_token() {
        assert_eq!(
            with_origin("curl {origin}/v1/models", Some("https://gateway.test")),
            "curl https://gateway.test/v1/models",
            "a declared origin replaces the token",
        );
        assert_eq!(
            with_origin("curl {origin}/v1/models", None),
            "curl {origin}/v1/models",
            "an undeclared origin leaves the token rather than inventing a host",
        );
        assert_eq!(
            with_origin("no host here", Some("https://gateway.test")),
            "no host here",
            "text without the token is unchanged",
        );
    }
}
