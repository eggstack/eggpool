//! Overflow-safe request, media, document, and token estimates.

use serde_json::Value;
use thiserror::Error;

pub const DEFAULT_MAX_REQUEST_BODY_BYTES: usize = 10 * 1024 * 1024;
/// Hard ceiling for a provider-bound request adapted from an admitted
/// inbound body. It matches the server's own maximum live request-body
/// limit, so any body admission accepted can always be forwarded.
pub const MAX_PROVIDER_REQUEST_BODY_BYTES: usize = 1024 * 1024 * 1024;
pub const MAX_SSE_FRAME_BYTES: usize = 64 * 1024;

/// Derive the provider-bound request ceiling from the live server limit.
///
/// The floor keeps the provider transport's historical 10 MiB bound when
/// an operator lowers the server limit; the ceiling matches the server's
/// own maximum so no admitted body is rejected during wire adaptation.
pub fn provider_request_body_limit(server_limit: u64) -> usize {
    usize::try_from(server_limit)
        .unwrap_or(MAX_PROVIDER_REQUEST_BODY_BYTES)
        .clamp(
            DEFAULT_MAX_REQUEST_BODY_BYTES,
            MAX_PROVIDER_REQUEST_BODY_BYTES,
        )
}
pub const MAX_ESTIMATED_INPUT_TOKENS: u64 = 128_000;
pub const CONTEXT_ESTIMATE_MIN_TOKENS: u64 = 1_000;
// Media/protocol acceptance constants are single-sourced in the wire kernel.
// Re-exported here so EggPool admission keeps its existing paths while the
// kernel remains the authority.
pub use crate::wire::decode::{
    MAX_AUDIO_BYTES, MAX_CACHE_MARKER_BYTES, MAX_IMAGE_BYTES, MAX_MEDIA_AGGREGATE_BYTES,
    MAX_MEDIA_ITEMS, MAX_MEDIA_TYPE_BYTES, MAX_MEDIA_URI_BYTES, MAX_PDF_BYTES,
};
pub const ESTIMATED_BYTES_PER_TOKEN: u64 = 3;
pub const ESTIMATED_TEXT_CHARS_PER_TOKEN: u64 = 4;
pub const ESTIMATED_NON_ASCII_BYTES_PER_TOKEN: u64 = 2;
pub const ESTIMATED_CONTEXT_BYTES_PER_TOKEN_FLOOR: u64 = 8;
const MAX_ESTIMATE_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LimitError {
    #[error("invalid {field}: expected a positive integer")]
    InvalidPositiveInteger { field: &'static str },
    #[error("invalid base64 payload")]
    InvalidBase64,
    #[error("base64 payload exceeds {kind} limit")]
    EncodedPayloadTooLarge { kind: &'static str },
}

pub fn estimate_input_tokens(body: &[u8]) -> u64 {
    if body.is_empty() {
        return CONTEXT_ESTIMATE_MIN_TOKENS;
    }
    let estimate = ceil_div(body.len() as u64, ESTIMATED_BYTES_PER_TOKEN);
    estimate.max(CONTEXT_ESTIMATE_MIN_TOKENS)
}

pub fn estimate_reservation_tokens(body: &[u8]) -> u64 {
    estimate_input_tokens(body).min(MAX_ESTIMATED_INPUT_TOKENS)
}

pub fn estimate_context_input_tokens(body: &[u8], value: &Value, extra_input_tokens: u64) -> u64 {
    let payload_estimate = estimate_json_value_tokens(value);
    let byte_floor = ceil_div(body.len() as u64, ESTIMATED_CONTEXT_BYTES_PER_TOKEN_FLOOR);
    payload_estimate.saturating_add(extra_input_tokens).max(
        byte_floor
            .saturating_add(extra_input_tokens)
            .max(CONTEXT_ESTIMATE_MIN_TOKENS),
    )
}

pub fn estimate_json_value_tokens(value: &Value) -> u64 {
    estimate_value(value, 0)
}

fn estimate_value(value: &Value, depth: usize) -> u64 {
    if depth >= MAX_ESTIMATE_DEPTH {
        return estimate_text_tokens(&value.to_string()).max(1);
    }
    match value {
        Value::String(text) => estimate_text_tokens(text),
        Value::Object(map) => map.iter().fold(1_u64, |total, (key, child)| {
            total
                .saturating_add(estimate_text_tokens(key))
                .saturating_add(estimate_value(child, depth + 1))
                .saturating_add(1)
        }),
        Value::Array(items) => items.iter().fold(0_u64, |total, item| {
            total.saturating_add(estimate_value(item, depth + 1))
        }),
        Value::Null | Value::Bool(_) => 1,
        Value::Number(number) => estimate_text_tokens(&number.to_string()).max(1),
    }
}

pub fn estimate_text_tokens(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    if text.is_ascii() {
        return ceil_div(text.len() as u64, ESTIMATED_TEXT_CHARS_PER_TOKEN);
    }
    let ascii_chars = text
        .chars()
        .filter(|character| character.is_ascii())
        .count() as u64;
    // ASCII characters are one byte each, so the ASCII count can never exceed
    // the byte length (and the all-ASCII input early-returns above).
    let non_ascii_bytes = (text.len() as u64).saturating_sub(ascii_chars);
    debug_assert!(ascii_chars <= text.len() as u64);
    ceil_div(ascii_chars, ESTIMATED_TEXT_CHARS_PER_TOKEN).saturating_add(ceil_div(
        non_ascii_bytes,
        ESTIMATED_NON_ASCII_BYTES_PER_TOKEN,
    ))
}

pub fn requested_output_tokens(
    value: &Value,
    protocol: &str,
    request_surface: &str,
) -> Result<Option<u64>, LimitError> {
    let keys: &[&str] = if request_surface == "responses" {
        &["max_output_tokens", "max_completion_tokens", "max_tokens"]
    } else if protocol == "anthropic" {
        &["max_tokens"]
    } else {
        &["max_completion_tokens", "max_tokens"]
    };
    let Some(object) = value.as_object() else {
        return Ok(None);
    };
    for key in keys {
        if let Some(candidate) = object.get(*key) {
            if candidate.is_null() {
                continue;
            }
            let Some(number) = candidate.as_u64() else {
                return Err(LimitError::InvalidPositiveInteger { field: key });
            };
            // `0` is not a positive integer: reject it instead of silently
            // falling back to the default reservation.
            if number == 0 {
                return Err(LimitError::InvalidPositiveInteger { field: key });
            }
            return Ok(Some(number));
        }
    }
    Ok(None)
}

pub fn decoded_base64_len(encoded: &str) -> Option<u64> {
    crate::wire::decode::decoded_base64_len(encoded)
}

pub fn base64_definitely_exceeds(encoded: &str, limit_bytes: u64) -> bool {
    crate::wire::decode::base64_definitely_exceeds(encoded, limit_bytes)
}

pub fn validate_base64(
    encoded: &str,
    limit_bytes: u64,
    kind: &'static str,
) -> Result<u64, LimitError> {
    crate::wire::decode::validate_base64(encoded, limit_bytes, kind).map_err(|error| match error {
        crate::wire::decode::MediaLimitError::InvalidBase64 => LimitError::InvalidBase64,
        crate::wire::decode::MediaLimitError::EncodedPayloadTooLarge { kind } => {
            LimitError::EncodedPayloadTooLarge { kind }
        }
    })
}

pub fn validate_media_type(media_type: &str) -> bool {
    crate::wire::decode::validate_media_type(media_type)
}

pub fn valid_reference(value: &str) -> bool {
    crate::wire::decode::valid_reference(value)
}

fn ceil_div(value: u64, divisor: u64) -> u64 {
    // All call sites pass non-zero constants; guard the private helper so a
    // future zero divisor saturates instead of underflowing `divisor - 1`
    // (debug panic / release wrap) and then dividing by zero.
    if divisor == 0 {
        debug_assert!(false, "ceil_div divisor must be positive");
        return u64::MAX;
    }
    value.saturating_add(divisor - 1) / divisor
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn zero_output_tokens_is_rejected_not_absent() {
        let value = json!({"model": "m", "max_tokens": 0});
        assert_eq!(
            requested_output_tokens(&value, "openai", "chat_completions"),
            Err(LimitError::InvalidPositiveInteger {
                field: "max_tokens"
            })
        );
    }

    #[test]
    fn positive_output_tokens_pass_through() {
        let value = json!({"model": "m", "max_tokens": 128});
        assert_eq!(
            requested_output_tokens(&value, "openai", "chat_completions"),
            Ok(Some(128))
        );
        let missing = json!({"model": "m"});
        assert_eq!(
            requested_output_tokens(&missing, "openai", "chat_completions"),
            Ok(None)
        );
    }
}
