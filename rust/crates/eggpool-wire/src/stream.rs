//! Bounded SSE framing and canonical streaming semantics.
//!
//! This module is deliberately below transport and above the finite wire
//! codecs.  It consumes bytes supplied by a caller, emits one bounded batch
//! of canonical events at a time, and reports terminal evidence.  It does
//! not own a socket, timeout, retry, handoff, cancellation, or finalization.

use std::{
    collections::BTreeMap,
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::codec::{CodecError, CodecOutput, CodecReasonCode, StreamAdapterKind};
use crate::ir::{
    CacheCounterStatus, CanonicalEvent, CanonicalEventType, CanonicalTool, CanonicalToolKind,
    CanonicalUsage, ClientSurface,
};

pub const MAX_SSE_FRAME_BYTES: usize = 64 * 1024;
const MAX_PROVIDER_ERROR_MESSAGE_BYTES: usize = 4 * 1024;
const MAX_TRANSLATED_ITEM_BYTES: usize = 256 * 1024;
const MAX_TRANSLATED_STREAM_BYTES: usize = 512 * 1024;
const MAX_ACTIVE_TOOL_CALLS: usize = 32;

static NEXT_TRANSLATED_RESPONSE_ID: AtomicU64 = AtomicU64::new(1);

/// One assembled SSE event.  Framing does not interpret provider JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub event: Option<String>,
    pub data: String,
    pub fields: Vec<(String, String)>,
    pub is_comment_only: bool,
    pub byte_count: usize,
}

/// Compatibility spelling for callers using the Python class name.
pub type SSEFrame = SseFrame;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SseDecodeError {
    #[error("SSE frame exceeded {limit} bytes")]
    FrameTooLarge { limit: usize },
    #[error("SSE decoder was used after EOF")]
    Finished,
}

/// Evidence returned by an SSE decoder at EOF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseDecodeResult {
    pub frames: Vec<SseFrame>,
    pub incomplete_frame: bool,
    pub invalid_utf8_replacements: usize,
    pub discarded_frame_count: usize,
}

/// Incremental UTF-8/SSE decoder with an explicit per-record bound.
pub struct SseDecoder {
    max_frame_bytes: usize,
    utf8_pending: Vec<u8>,
    line_buffer: String,
    line_buffer_bytes: usize,
    pending_cr: bool,
    fields: Vec<(String, String)>,
    data_lines: Vec<String>,
    event: Option<String>,
    frame_bytes: usize,
    invalid_utf8_replacements: usize,
    finished: bool,
}

impl fmt::Debug for SseDecoder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SseDecoder")
            .field("max_frame_bytes", &self.max_frame_bytes)
            .field("line_buffer_bytes", &self.line_buffer_bytes)
            .field("frame_bytes", &self.frame_bytes)
            .field("fields", &self.fields.len())
            .field("data_lines", &self.data_lines.len())
            .field("invalid_utf8_replacements", &self.invalid_utf8_replacements)
            .finish()
    }
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::new(MAX_SSE_FRAME_BYTES)
    }
}

impl SseDecoder {
    #[must_use]
    pub const fn new(max_frame_bytes: usize) -> Self {
        Self {
            max_frame_bytes,
            utf8_pending: Vec::new(),
            line_buffer: String::new(),
            line_buffer_bytes: 0,
            pending_cr: false,
            fields: Vec::new(),
            data_lines: Vec::new(),
            event: None,
            frame_bytes: 0,
            invalid_utf8_replacements: 0,
            finished: false,
        }
    }

    /// Consume arbitrary bytes and return only complete records.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<SseFrame>, SseDecodeError> {
        if self.finished {
            return Err(SseDecodeError::Finished);
        }
        let text = self.decode_utf8(bytes);
        let mut frames = Vec::new();
        for character in text.chars() {
            if self.pending_cr {
                self.pending_cr = false;
                if character == '\n' {
                    self.finish_line(&mut frames)?;
                    continue;
                }
                self.finish_line(&mut frames)?;
            }
            match character {
                '\r' => self.pending_cr = true,
                '\n' => self.finish_line(&mut frames)?,
                character => {
                    self.line_buffer.push(character);
                    self.line_buffer_bytes += character.len_utf8();
                    if self.line_buffer_bytes > self.max_frame_bytes {
                        return Err(SseDecodeError::FrameTooLarge {
                            limit: self.max_frame_bytes,
                        });
                    }
                }
            }
        }
        Ok(frames)
    }

    /// Flush the UTF-8 decoder and the final unterminated SSE record.
    pub fn finish(&mut self) -> Result<SseDecodeResult, SseDecodeError> {
        if self.finished {
            return Ok(SseDecodeResult {
                frames: Vec::new(),
                incomplete_frame: false,
                invalid_utf8_replacements: 0,
                discarded_frame_count: 0,
            });
        }
        self.finished = true;
        let tail = self.decode_utf8_final();
        let mut frames = Vec::new();
        for character in tail.chars() {
            if self.pending_cr {
                self.pending_cr = false;
                if character == '\n' {
                    self.finish_line(&mut frames)?;
                    continue;
                }
                self.finish_line(&mut frames)?;
            }
            match character {
                '\r' => self.pending_cr = true,
                '\n' => self.finish_line(&mut frames)?,
                character => {
                    self.line_buffer.push(character);
                    self.line_buffer_bytes += character.len_utf8();
                    if self.line_buffer_bytes > self.max_frame_bytes {
                        return Err(SseDecodeError::FrameTooLarge {
                            limit: self.max_frame_bytes,
                        });
                    }
                }
            }
        }
        if self.pending_cr {
            self.pending_cr = false;
            self.finish_line(&mut frames)?;
        } else if !self.line_buffer.is_empty() {
            self.finish_line(&mut frames)?;
        }
        if !self.fields.is_empty()
            && let Some(frame) = self.emit_frame()
        {
            frames.push(frame);
        }
        Ok(SseDecodeResult {
            frames,
            incomplete_frame: false,
            invalid_utf8_replacements: self.invalid_utf8_replacements,
            discarded_frame_count: 0,
        })
    }

    #[must_use]
    pub const fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    #[must_use]
    pub fn line_buffer(&self) -> &str {
        &self.line_buffer
    }

    fn decode_utf8(&mut self, bytes: &[u8]) -> String {
        self.utf8_pending.extend_from_slice(bytes);
        self.decode_utf8_pending(false)
    }

    fn decode_utf8_final(&mut self) -> String {
        self.decode_utf8_pending(true)
    }

    fn decode_utf8_pending(&mut self, final_chunk: bool) -> String {
        let mut output = String::new();
        loop {
            match std::str::from_utf8(&self.utf8_pending) {
                Ok(text) => {
                    output.push_str(text);
                    self.utf8_pending.clear();
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    output.push_str(
                        std::str::from_utf8(&self.utf8_pending[..valid]).unwrap_or_default(),
                    );
                    if let Some(length) = error.error_len() {
                        output.push('\u{fffd}');
                        self.invalid_utf8_replacements += 1;
                        self.utf8_pending.drain(..valid + length);
                    } else if final_chunk {
                        output.push('\u{fffd}');
                        self.invalid_utf8_replacements += 1;
                        self.utf8_pending.clear();
                        break;
                    } else {
                        let remainder = self.utf8_pending.split_off(valid);
                        self.utf8_pending = remainder;
                        break;
                    }
                }
            }
        }
        output
    }

    fn finish_line(&mut self, frames: &mut Vec<SseFrame>) -> Result<(), SseDecodeError> {
        self.frame_bytes = self
            .frame_bytes
            .checked_add(self.line_buffer_bytes + 1)
            .ok_or(SseDecodeError::FrameTooLarge {
                limit: self.max_frame_bytes,
            })?;
        if self.frame_bytes > self.max_frame_bytes {
            return Err(SseDecodeError::FrameTooLarge {
                limit: self.max_frame_bytes,
            });
        }
        let line = std::mem::take(&mut self.line_buffer);
        self.line_buffer_bytes = 0;
        if line.is_empty() {
            if let Some(frame) = self.emit_frame() {
                frames.push(frame);
            }
        } else {
            self.process_line(&line);
        }
        Ok(())
    }

    fn process_line(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix(':') {
            self.fields.push((String::new(), rest.to_owned()));
            return;
        }
        let (name, value) = line.split_once(':').map_or((line, ""), |(name, value)| {
            (name, value.strip_prefix(' ').unwrap_or(value))
        });
        let name = name.to_owned();
        let value = value.to_owned();
        self.fields.push((name.clone(), value.clone()));
        match name.as_str() {
            "event" => self.event = Some(value),
            "data" => self.data_lines.push(value),
            _ => {}
        }
    }

    fn emit_frame(&mut self) -> Option<SseFrame> {
        if self.fields.is_empty() {
            self.reset_frame();
            return None;
        }
        let fields = std::mem::take(&mut self.fields);
        let data_lines = std::mem::take(&mut self.data_lines);
        let frame = SseFrame {
            event: self.event.take(),
            data: data_lines.join("\n"),
            is_comment_only: fields.iter().all(|(name, _)| name.is_empty()),
            byte_count: self.frame_bytes,
            fields,
        };
        self.frame_bytes = 0;
        Some(frame)
    }

    fn reset_frame(&mut self) {
        self.fields.clear();
        self.data_lines.clear();
        self.event = None;
        self.frame_bytes = 0;
    }
}

/// Provider-native evidence for a stream terminal event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalEvidence {
    OpenaiDone,
    ResponsesCompleted,
    ResponsesIncomplete,
    ResponsesFailed,
    AnthropicMessageStop,
    GeminiCompleted,
    GeminiIncomplete,
    ProviderError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTerminalOutcome {
    Success,
    Incomplete,
    ProviderError,
    Malformed,
    EofBeforeBody,
    EofAfterPartialBody,
}

/// Selects whether a stream is forwarded source-natively or synthesized from
/// canonical events for the caller's surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamForwardingMode {
    NativeObserved,
    Translated,
}

/// Bounded summary consumed by the later coordinator/finalization boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamTerminalSummary {
    pub outcome: StreamTerminalOutcome,
    pub evidence: Option<TerminalEvidence>,
    pub saw_payload: bool,
    pub saw_terminal_event: bool,
    pub saw_usage_completion: bool,
    pub missing_final_usage: bool,
    pub incomplete_frame_at_eof: bool,
    pub parser_error_count: usize,
    pub bytes_observed: usize,
    pub usage: Option<CanonicalUsage>,
}

#[derive(Debug, Error)]
pub enum StreamError {
    #[error(transparent)]
    Framing(#[from] SseDecodeError),
    #[error("malformed provider stream event: {0:?}")]
    MalformedEvent(CodecReasonCode),
}

trait CanonicalEventSink {
    fn push(&mut self, event: CanonicalEvent);
}

impl CanonicalEventSink for Vec<CanonicalEvent> {
    fn push(&mut self, event: CanonicalEvent) {
        Vec::push(self, event);
    }
}

#[derive(Debug, Default)]
struct NativeObservationSink {
    usage: UsageAccumulator,
    saw_error: bool,
}

impl CanonicalEventSink for NativeObservationSink {
    fn push(&mut self, event: CanonicalEvent) {
        if let Some(usage) = event.usage.as_ref() {
            self.usage
                .merge(usage, matches!(event.event_type, CanonicalEventType::Usage));
        }
        self.saw_error |= event.event_type == CanonicalEventType::Error;
    }
}

/// Bounded facts observed by the native Responses streaming path without
/// materializing a discarded canonical-event batch.
///
/// # Bounded observation contract
///
/// Native forwarding keeps source bytes caller-owned: the runtime forwards
/// the exact bytes it received while the kernel observes only bounded
/// protocol facts through [`StreamEventDecoder::observe_native_push`] and
/// [`StreamEventDecoder::finalize_observed`]. No complete stream is buffered,
/// no payload content is retained, and usage folds through the same bounded
/// accumulator as translated decoding. `saw_terminal_event` reports whether
/// a terminal Responses event (`response.completed` / `response.incomplete` /
/// `response.failed` / `error`) was observed so far; terminal evidence,
/// usage completeness, and EOF/malformed distinctions remain available from
/// the final [`StreamTerminalSummary`] exactly as on the translated path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeStreamObservation {
    pub saw_terminal_event: bool,
    /// Terminal evidence observed for the first time by this push, so a
    /// caller forwarding the original bytes can end the stream as soon as the
    /// provider's authoritative terminal has been delivered.
    pub terminal_evidence: Option<TerminalEvidence>,
}

/// Incremental canonical event decoder and usage/terminal observer.
pub struct StreamEventDecoder {
    adapter: StreamAdapterKind,
    framing: SseDecoder,
    usage: UsageAccumulator,
    evidence: Option<TerminalEvidence>,
    saw_payload: bool,
    saw_terminal_event: bool,
    parser_error_count: usize,
    bytes_observed: usize,
    post_terminal_data: bool,
    finalized: bool,
    framing_error: bool,
    source_identity: Option<SourceIdentityState>,
}

/// Stream-scoped source identity that canonical events must agree on.
///
/// Both halves of one provider-side call (the start event and its argument
/// deltas) have to resolve to a single identity, otherwise the client
/// encoder opens a separate tool item for each half. State exists only for
/// the dialects that stream a call identity across frames.
#[derive(Debug, Default)]
struct SourceIdentityState {
    /// Responses `response.output_item` identity to `function_call` identity.
    item_to_call: BTreeMap<String, String>,
    /// Responses item identities already closed by a `*.output_item.done`.
    completed_calls: BTreeMap<String, bool>,
    /// Next synthetic call identity for sources that omit the identity.
    next_synthetic_call: usize,
}

impl fmt::Debug for StreamEventDecoder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("StreamEventDecoder")
            .field("adapter", &self.adapter)
            .field("saw_payload", &self.saw_payload)
            .field("saw_terminal_event", &self.saw_terminal_event)
            .field("parser_error_count", &self.parser_error_count)
            .field("bytes_observed", &self.bytes_observed)
            .finish()
    }
}

impl StreamEventDecoder {
    #[must_use]
    pub fn new(adapter: StreamAdapterKind) -> Self {
        Self::with_limit(adapter, MAX_SSE_FRAME_BYTES)
    }

    #[must_use]
    pub fn with_limit(adapter: StreamAdapterKind, max_frame_bytes: usize) -> Self {
        Self {
            adapter,
            framing: SseDecoder::new(max_frame_bytes),
            usage: UsageAccumulator::default(),
            evidence: None,
            saw_payload: false,
            saw_terminal_event: false,
            parser_error_count: 0,
            bytes_observed: 0,
            post_terminal_data: false,
            finalized: false,
            framing_error: false,
            source_identity: matches!(
                adapter,
                StreamAdapterKind::OpenaiResponsesSse | StreamAdapterKind::GeminiGenerateContentSse
            )
            .then(SourceIdentityState::default),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<CanonicalEvent>, StreamError> {
        if self.finalized {
            return Err(StreamError::Framing(SseDecodeError::Finished));
        }
        self.bytes_observed = self.bytes_observed.saturating_add(bytes.len());
        let frames = match self.framing.feed(bytes) {
            Ok(frames) => frames,
            Err(error) => {
                self.framing_error = true;
                return Err(error.into());
            }
        };
        self.decode_frames(frames)
    }

    /// Observe caller-owned native bytes without taking them.
    ///
    /// Feeds `bytes` through framing and folds bounded terminal/usage facts
    /// without materializing (or returning) canonical events, so the caller
    /// can forward the original bytes unchanged. See
    /// [`NativeStreamObservation`] for the contract.
    pub fn observe_native_push(
        &mut self,
        bytes: &[u8],
    ) -> Result<NativeStreamObservation, StreamError> {
        if self.finalized {
            return Err(StreamError::Framing(SseDecodeError::Finished));
        }
        self.bytes_observed = self.bytes_observed.saturating_add(bytes.len());
        let frames = match self.framing.feed(bytes) {
            Ok(frames) => frames,
            Err(error) => {
                self.framing_error = true;
                return Err(error.into());
            }
        };
        let terminal_evidence = self.observe_frames(frames)?;
        Ok(NativeStreamObservation {
            saw_terminal_event: terminal_evidence.is_some(),
            terminal_evidence,
        })
    }

    pub fn finalize(&mut self) -> Result<StreamTerminalSummary, StreamError> {
        let (_, summary) = self.finalize_events()?;
        Ok(summary)
    }

    /// Finalize the native-observed path: flush framing, fold remaining
    /// observed facts, and report the terminal summary. The observed summary
    /// is directly comparable to the translated-decoding summary for the
    /// same bytes (same outcome vocabulary, same EOF/malformed
    /// distinctions); only the forwarded representation differs
    /// (caller-owned source bytes vs. synthesized canonical events).
    pub fn finalize_observed(&mut self) -> Result<StreamTerminalSummary, StreamError> {
        if self.finalized {
            return Ok(self.summary(false));
        }
        self.finalized = true;
        let result = match self.framing.finish() {
            Ok(result) => result,
            Err(error) => {
                self.framing_error = true;
                return Err(error.into());
            }
        };
        let _ = self.observe_frames(result.frames)?;
        Ok(self.summary(result.incomplete_frame))
    }

    /// Flush framing and return events found in the final partial record.
    pub fn finalize_events(
        &mut self,
    ) -> Result<(Vec<CanonicalEvent>, StreamTerminalSummary), StreamError> {
        if self.finalized {
            return Ok((Vec::new(), self.summary(false)));
        }
        self.finalized = true;
        let result = match self.framing.finish() {
            Ok(result) => result,
            Err(error) => {
                self.framing_error = true;
                return Err(error.into());
            }
        };
        let events = self.decode_frames(result.frames)?;
        Ok((events, self.summary(result.incomplete_frame)))
    }

    /// Alias matching the terminology used by the Python stream boundary.
    pub fn finish(&mut self) -> Result<(Vec<CanonicalEvent>, StreamTerminalSummary), StreamError> {
        self.finalize_events()
    }

    #[must_use]
    pub fn usage(&self) -> Option<CanonicalUsage> {
        self.usage.value()
    }

    /// Wire-level terminal evidence observed so far.
    ///
    /// A canonical `ResponseComplete` event is *not* wire terminal evidence:
    /// an OpenAI chat upstream reports its stop in a `finish_reason` chunk
    /// and still sends a usage frame before `[DONE]`. Callers that take
    /// ownership of a stream must consult this instead of inferring the
    /// terminal from an event, or they stop reading before the trailing
    /// usage frame arrives.
    #[must_use]
    pub const fn terminal_evidence(&self) -> Option<TerminalEvidence> {
        self.evidence
    }

    fn decode_frames(&mut self, frames: Vec<SseFrame>) -> Result<Vec<CanonicalEvent>, StreamError> {
        let mut events = Vec::new();
        for frame in frames {
            if !carries_decodable_payload(&frame) {
                continue;
            }
            if !frame.data.is_empty() {
                self.saw_payload = true;
            }
            if self.saw_terminal_event && !frame.data.is_empty() {
                self.post_terminal_data = true;
            }
            let mut frame_value = Map::new();
            frame_value.insert("data".into(), Value::String(frame.data.clone()));
            if let Some(event) = &frame.event {
                frame_value.insert("event".into(), Value::String(event.clone()));
            }
            let decoded = match decode_stream_event_with_state(
                self.adapter,
                &Value::Object(frame_value),
                self.source_identity.as_mut(),
            ) {
                Ok(decoded) => decoded.value,
                Err(error) => {
                    self.parser_error_count += 1;
                    self.framing_error = true;
                    return Err(StreamError::MalformedEvent(error.reason));
                }
            };
            self.observe_terminal(&frame, &decoded);
            for event in decoded {
                if let Some(usage) = event.usage.as_ref() {
                    if matches!(self.adapter, StreamAdapterKind::AnthropicMessagesSse) {
                        // Anthropic counters are cumulative and restated, so
                        // the later value replaces the earlier one instead of
                        // being added to it.
                        self.usage.merge_cumulative(
                            usage,
                            matches!(event.event_type, CanonicalEventType::Usage),
                        );
                    } else {
                        self.usage
                            .merge(usage, matches!(event.event_type, CanonicalEventType::Usage));
                    }
                }
                events.push(event);
            }
        }
        Ok(events)
    }

    fn observe_frames(
        &mut self,
        frames: Vec<SseFrame>,
    ) -> Result<Option<TerminalEvidence>, StreamError> {
        let mut first_evidence = None;
        for frame in frames {
            if !carries_decodable_payload(&frame) {
                continue;
            }
            if !frame.data.is_empty() {
                self.saw_payload = true;
            }
            if self.saw_terminal_event && !frame.data.is_empty() {
                self.post_terminal_data = true;
            }
            // Observation records exactly two kinds of fact: the terminal
            // outcome and final usage. A frame that cannot carry either is
            // never parsed, and a parse failure is recorded against that one
            // frame instead of failing the call. The caller owns these bytes
            // and forwards them unchanged, so propagating the error would
            // discard a valid chunk of a live client stream over one frame the
            // decoder does not model. The recorded error still classifies the
            // stream as malformed when it is finalized.
            if !carries_observable_facts(self.adapter, &frame) {
                continue;
            }
            let mut frame_value = Map::new();
            frame_value.insert("data".into(), Value::String(frame.data.clone()));
            if let Some(event) = &frame.event {
                frame_value.insert("event".into(), Value::String(event.clone()));
            }
            let mut sink = NativeObservationSink::default();
            if decode_stream_event_into(
                self.adapter,
                &Value::Object(frame_value),
                self.source_identity.as_mut(),
                &mut sink,
            )
            .is_err()
            {
                self.parser_error_count += 1;
                self.framing_error = true;
                continue;
            }
            self.usage.absorb(&sink.usage);
            let observed = self.observe_native_terminal(&frame, sink.saw_error);
            if first_evidence.is_none() {
                first_evidence = observed;
            }
        }
        Ok(first_evidence)
    }

    fn observe_terminal(&mut self, frame: &SseFrame, events: &[CanonicalEvent]) {
        let event_name = frame.event.as_deref().unwrap_or_default();
        let data_done = is_openai_done(&frame.data);
        let evidence = match self.adapter {
            StreamAdapterKind::OpenaiChatSse if data_done => Some(TerminalEvidence::OpenaiDone),
            StreamAdapterKind::AnthropicMessagesSse if event_name == "message_stop" => {
                Some(TerminalEvidence::AnthropicMessageStop)
            }
            StreamAdapterKind::OpenaiResponsesSse => match event_name {
                "response.completed" => Some(TerminalEvidence::ResponsesCompleted),
                "response.incomplete" => Some(TerminalEvidence::ResponsesIncomplete),
                "response.failed" => Some(TerminalEvidence::ResponsesFailed),
                "error" => Some(TerminalEvidence::ProviderError),
                _ => None,
            },
            StreamAdapterKind::GeminiInteractionsSse if event_name == "interaction.completed" => {
                let status = events
                    .iter()
                    .find_map(|event| event.finish_reason.as_deref());
                Some(if matches!(status, Some("completed" | "requires_action")) {
                    TerminalEvidence::GeminiCompleted
                } else {
                    TerminalEvidence::GeminiIncomplete
                })
            }
            StreamAdapterKind::GeminiGenerateContentSse => {
                let finish = events
                    .iter()
                    .find_map(|event| event.finish_reason.as_deref());
                finish.map(|reason| {
                    if reason == "STOP" {
                        TerminalEvidence::GeminiCompleted
                    } else {
                        TerminalEvidence::GeminiIncomplete
                    }
                })
            }
            _ if event_name == "error" => Some(TerminalEvidence::ProviderError),
            _ => None,
        };
        if let Some(evidence) = evidence {
            if self.saw_terminal_event {
                self.post_terminal_data = true;
            } else {
                self.evidence = Some(evidence);
                self.saw_terminal_event = true;
            }
        }
        if events
            .iter()
            .any(|event| event.event_type == CanonicalEventType::Error)
        {
            self.evidence = Some(TerminalEvidence::ProviderError);
            self.saw_terminal_event = true;
        }
    }

    /// Fold one observed frame and report the terminal evidence it carried, if
    /// any.
    fn observe_native_terminal(
        &mut self,
        frame: &SseFrame,
        saw_error: bool,
    ) -> Option<TerminalEvidence> {
        let event_name = frame.event.as_deref().unwrap_or_default();
        let evidence = match event_name {
            "response.completed" => Some(TerminalEvidence::ResponsesCompleted),
            "response.incomplete" => Some(TerminalEvidence::ResponsesIncomplete),
            "response.failed" => Some(TerminalEvidence::ResponsesFailed),
            "error" => Some(TerminalEvidence::ProviderError),
            _ => None,
        };
        let observed = evidence.or_else(|| saw_error.then_some(TerminalEvidence::ProviderError));
        if let Some(evidence) = evidence {
            if self.saw_terminal_event {
                self.post_terminal_data = true;
            } else {
                self.evidence = Some(evidence);
                self.saw_terminal_event = true;
            }
        }
        if saw_error {
            self.evidence = Some(TerminalEvidence::ProviderError);
            self.saw_terminal_event = true;
        }
        observed
    }

    fn summary(&self, incomplete_frame_at_eof: bool) -> StreamTerminalSummary {
        let outcome = if self.framing_error || self.parser_error_count > 0 {
            StreamTerminalOutcome::Malformed
        } else {
            match self.evidence {
                Some(
                    TerminalEvidence::OpenaiDone
                    | TerminalEvidence::ResponsesCompleted
                    | TerminalEvidence::AnthropicMessageStop
                    | TerminalEvidence::GeminiCompleted,
                ) => StreamTerminalOutcome::Success,
                Some(
                    TerminalEvidence::ResponsesIncomplete
                    | TerminalEvidence::ResponsesFailed
                    | TerminalEvidence::GeminiIncomplete,
                ) => StreamTerminalOutcome::Incomplete,
                Some(TerminalEvidence::ProviderError) => StreamTerminalOutcome::ProviderError,
                None if !self.saw_payload => StreamTerminalOutcome::EofBeforeBody,
                None => StreamTerminalOutcome::EofAfterPartialBody,
            }
        };
        let usage = self.usage.value();
        StreamTerminalSummary {
            outcome,
            evidence: self.evidence,
            saw_payload: self.saw_payload,
            saw_terminal_event: self.saw_terminal_event,
            saw_usage_completion: self.usage.complete,
            missing_final_usage: matches!(outcome, StreamTerminalOutcome::Success)
                && !self.usage.complete,
            incomplete_frame_at_eof,
            parser_error_count: self.parser_error_count + usize::from(self.post_terminal_data),
            bytes_observed: self.bytes_observed,
            usage,
        }
    }
}

#[derive(Debug, Default)]
struct UsageAccumulator {
    value: CanonicalUsage,
    present: bool,
    complete: bool,
}

impl UsageAccumulator {
    fn merge(&mut self, incoming: &CanonicalUsage, complete: bool) {
        self.present = true;
        self.complete |= complete;
        self.value.input_tokens = add_optional(self.value.input_tokens, incoming.input_tokens);
        self.value.input_tokens_reported = add_optional(
            self.value.input_tokens_reported,
            incoming.input_tokens_reported,
        );
        self.value.output_tokens = add_optional(self.value.output_tokens, incoming.output_tokens);
        self.value.total_tokens = add_optional(self.value.total_tokens, incoming.total_tokens);
        self.value.cached_input_tokens =
            add_optional(self.value.cached_input_tokens, incoming.cached_input_tokens);
        self.value.cache_read_input_tokens = add_optional(
            self.value.cache_read_input_tokens,
            incoming.cache_read_input_tokens,
        );
        self.value.cache_creation_input_tokens = add_optional(
            self.value.cache_creation_input_tokens,
            incoming.cache_creation_input_tokens,
        );
        self.value.cache_write_input_tokens = add_optional(
            self.value.cache_write_input_tokens,
            incoming.cache_write_input_tokens,
        );
        self.value.reasoning_tokens =
            add_optional(self.value.reasoning_tokens, incoming.reasoning_tokens);
        if incoming.cache_counter_status == CacheCounterStatus::Reported {
            self.value.cache_counter_status = CacheCounterStatus::Reported;
        } else if self.value.cache_counter_status == CacheCounterStatus::UnknownFormat {
            self.value.cache_counter_status = incoming.cache_counter_status;
        }
    }

    fn value(&self) -> Option<CanonicalUsage> {
        self.present.then(|| self.value.clone())
    }

    /// Fold a usage frame that restates cumulative counters.
    ///
    /// Anthropic reports running totals: `message_start` opens with
    /// `input_tokens` and a small `output_tokens`, and `message_delta`
    /// restates the prompt alongside the grown completion count. Adding them
    /// (the `merge` behavior other dialects need) would double-count the
    /// prompt, so the later cumulative value replaces the earlier one. Fields
    /// the frame omits keep their previous value, so a stream that reports
    /// input tokens only at the start still retains them.
    fn merge_cumulative(&mut self, incoming: &CanonicalUsage, complete: bool) {
        self.present = true;
        self.complete |= complete;
        replace_present(&mut self.value.input_tokens, incoming.input_tokens);
        replace_present(
            &mut self.value.input_tokens_reported,
            incoming.input_tokens_reported,
        );
        replace_present(&mut self.value.output_tokens, incoming.output_tokens);
        replace_present(&mut self.value.total_tokens, incoming.total_tokens);
        replace_present(
            &mut self.value.cached_input_tokens,
            incoming.cached_input_tokens,
        );
        replace_present(
            &mut self.value.cache_read_input_tokens,
            incoming.cache_read_input_tokens,
        );
        replace_present(
            &mut self.value.cache_creation_input_tokens,
            incoming.cache_creation_input_tokens,
        );
        replace_present(
            &mut self.value.cache_write_input_tokens,
            incoming.cache_write_input_tokens,
        );
        replace_present(&mut self.value.reasoning_tokens, incoming.reasoning_tokens);
        if incoming.cache_counter_status == CacheCounterStatus::Reported {
            self.value.cache_counter_status = CacheCounterStatus::Reported;
        }
    }

    fn absorb(&mut self, incoming: &Self) {
        if !incoming.present {
            return;
        }
        self.merge(&incoming.value, incoming.complete);
    }
}

fn add_optional(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.saturating_add(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn replace_present(slot: &mut Option<u64>, incoming: Option<u64>) {
    if incoming.is_some() {
        *slot = incoming;
    }
}

fn bounded_string(value: Option<&Value>, limit: usize) -> Option<String> {
    value.and_then(Value::as_str).map(|text| {
        if text.len() <= limit {
            text.to_owned()
        } else {
            let mut end = limit;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            text[..end].to_owned()
        }
    })
}

fn string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(ToOwned::to_owned)
}

fn index(value: Option<&Value>) -> Option<usize> {
    value
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

/// OpenAI's terminal sentinel.  The parser and the terminal observer must agree
/// on it: the decoder runs first, so an intolerant comparison here would abort
/// the stream before the tolerant observer could classify the frame.
const OPENAI_DONE_SENTINEL: &str = "[DONE]";

fn is_openai_done(data: &str) -> bool {
    data.trim() == OPENAI_DONE_SENTINEL
}

/// A frame is only decoded when it carries a `data` field with a non-empty
/// buffer.  The SSE grammar dispatches an event for an empty data buffer (the
/// common provider keep-alive `data:\n\n`), but there is no canonical event for
/// it, so such a frame is a no-op instead of a malformed-event abort.
fn carries_decodable_payload(frame: &SseFrame) -> bool {
    if frame.is_comment_only || !frame.fields.iter().any(|(name, _)| name == "data") {
        return false;
    }
    !frame.data.trim().is_empty()
}

/// Whether parsing this frame can still change a native observation.
///
/// The Responses dialect states its terminal outcome and its final usage in
/// the frame's own `event:` name, so a frame under any other name carries
/// neither. Those frames are not parsed at all: an unknown vendor event, or a
/// known event whose payload the decoder cannot read, must not be reported as
/// a parse error and must never cost a live stream its bytes. A frame without
/// an `event:` line is always parsed because its name lives in the payload.
/// Other dialects derive every fact from the payload, so they always parse.
fn carries_observable_facts(adapter: StreamAdapterKind, frame: &SseFrame) -> bool {
    if adapter != StreamAdapterKind::OpenaiResponsesSse {
        return true;
    }
    match frame.event.as_deref() {
        None => true,
        // Exactly the names `observe_native_terminal` maps, plus frames with
        // no `event:` line.
        Some("response.completed" | "response.incomplete" | "response.failed" | "error") => true,
        Some(_) => false,
    }
}

fn array(value: Option<&Value>) -> Option<&Vec<Value>> {
    value.and_then(Value::as_array)
}

fn event_name(frame: &Map<String, Value>, payload: &Map<String, Value>) -> Option<String> {
    string(frame.get("event"))
        .or_else(|| string(payload.get("type")))
        .or_else(|| string(payload.get("event_type")))
}

fn payload_value(frame: &Value) -> Result<(Map<String, Value>, Option<String>), CodecError> {
    let frame_object = frame
        .as_object()
        .ok_or_else(|| CodecError::new(CodecReasonCode::MalformedProviderEvent))?;
    let data = frame_object.get("data").unwrap_or(frame);
    if data.as_str().is_some_and(is_openai_done) {
        return Ok((Map::new(), Some(OPENAI_DONE_SENTINEL.into())));
    }
    let payload = match data {
        Value::Object(object) => object.clone(),
        Value::String(text) => serde_json::from_str::<Value>(text)
            .map_err(|_| CodecError::new(CodecReasonCode::MalformedProviderEvent))?
            .as_object()
            .cloned()
            .ok_or_else(|| CodecError::new(CodecReasonCode::MalformedProviderEvent))?,
        _ => return Err(CodecError::new(CodecReasonCode::MalformedProviderEvent)),
    };
    Ok((payload, None))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageProtocol {
    Openai,
    Anthropic,
    Gemini,
}

fn usage_from(value: Option<&Value>, protocol: UsageProtocol) -> Option<CanonicalUsage> {
    let object = value?.as_object()?;
    let mut usage = CanonicalUsage {
        cache_counter_status: CacheCounterStatus::NotReported,
        ..CanonicalUsage::default()
    };
    match protocol {
        UsageProtocol::Openai => {
            let reported_prompt_tokens = token(
                object
                    .get("prompt_tokens")
                    .or_else(|| object.get("input_tokens")),
            );
            usage.input_tokens_reported = reported_prompt_tokens;
            usage.output_tokens = token(
                object
                    .get("completion_tokens")
                    .or_else(|| object.get("output_tokens")),
            );
            usage.total_tokens = token(object.get("total_tokens"));
            if let Some(details) = object
                .get("prompt_tokens_details")
                .or_else(|| object.get("input_tokens_details"))
                .and_then(Value::as_object)
            {
                usage.cache_read_input_tokens = token(details.get("cached_tokens"));
                usage.cache_write_input_tokens = token(details.get("cache_write_tokens"));
                if details.contains_key("cached_tokens")
                    || details.contains_key("cache_write_tokens")
                {
                    usage.cache_counter_status = CacheCounterStatus::Reported;
                }
            }
            if usage.cache_read_input_tokens.is_none() {
                usage.cache_read_input_tokens = token(object.get("cache_read_input_tokens"));
            }
            if usage.cache_read_input_tokens.is_some()
                || usage.cache_write_input_tokens.is_some()
                || object.contains_key("cache_read_input_tokens")
            {
                usage.cache_counter_status = CacheCounterStatus::Reported;
            }
            usage.input_tokens = CanonicalUsage::uncached_input_tokens(
                reported_prompt_tokens,
                usage.cache_read_input_tokens,
            )
            .ok()?;
            usage.cached_input_tokens = usage.cached_input_total();
            if let Some(details) = object
                .get("completion_tokens_details")
                .and_then(Value::as_object)
            {
                usage.reasoning_tokens = token(details.get("reasoning_tokens"));
            }
            if usage.total_tokens.is_none()
                || (usage.total_tokens == Some(0)
                    && (reported_prompt_tokens.unwrap_or(0) != 0
                        || usage.output_tokens.unwrap_or(0) != 0))
            {
                usage.total_tokens = usage.accounting().total_tokens;
            }
        }
        UsageProtocol::Anthropic => {
            usage.input_tokens = token(
                object
                    .get("input_tokens")
                    .or_else(|| object.get("prompt_tokens")),
            );
            usage.input_tokens_reported = usage.input_tokens;
            usage.output_tokens = token(
                object
                    .get("output_tokens")
                    .or_else(|| object.get("completion_tokens")),
            );
            usage.cache_read_input_tokens = token(object.get("cache_read_input_tokens"));
            usage.cache_creation_input_tokens = token(object.get("cache_creation_input_tokens"));
            if usage.cache_read_input_tokens.is_some()
                || usage.cache_creation_input_tokens.is_some()
                || object.contains_key("cache_read_input_tokens")
                || object.contains_key("cache_creation_input_tokens")
            {
                usage.cache_counter_status = CacheCounterStatus::Reported;
            }
            usage.cache_write_input_tokens = usage.cache_creation_input_tokens;
            usage.cached_input_tokens = usage.cached_input_total();
            usage.total_tokens = usage.accounting().total_tokens;
        }
        UsageProtocol::Gemini => {
            let reported_prompt_tokens = token(
                object
                    .get("total_input_tokens")
                    .or_else(|| object.get("promptTokenCount")),
            );
            usage.input_tokens_reported = reported_prompt_tokens;
            usage.output_tokens = token(
                object
                    .get("total_output_tokens")
                    .or_else(|| object.get("candidatesTokenCount")),
            );
            usage.total_tokens = token(
                object
                    .get("total_tokens")
                    .or_else(|| object.get("totalTokenCount")),
            );
            usage.cache_read_input_tokens = token(object.get("cachedContentTokenCount"));
            if usage.cache_read_input_tokens.is_some()
                || object.contains_key("cachedContentTokenCount")
            {
                usage.cache_counter_status = CacheCounterStatus::Reported;
            }
            usage.input_tokens = CanonicalUsage::uncached_input_tokens(
                reported_prompt_tokens,
                usage.cache_read_input_tokens,
            )
            .ok()?;
            usage.cached_input_tokens = usage.cached_input_total();
            if usage.total_tokens.is_none() {
                usage.total_tokens = usage.accounting().total_tokens;
            }
        }
    }
    Some(usage)
}

/// Normalize one provider usage object while preserving absent/unknown shape.
///
/// `None` means the provider omitted usage entirely.  `Some` with
/// `UnknownFormat` means a usage value was present but was not an object the
/// selected provider family understands.  Numeric zero remains `Some(0)`.
pub fn normalize_usage(value: Option<&Value>, protocol: UsageProtocol) -> Option<CanonicalUsage> {
    let value = value?;
    if !value.is_object() {
        return Some(CanonicalUsage::default());
    }
    usage_from(Some(value), protocol)
}

fn token(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64)
}

fn stream_usage_value(adapter: StreamAdapterKind, payload: &Map<String, Value>) -> Option<&Value> {
    match adapter {
        StreamAdapterKind::OpenaiChatSse => payload.get("usage"),
        StreamAdapterKind::OpenaiResponsesSse => object(payload.get("response"))
            .and_then(|response| response.get("usage"))
            .or_else(|| payload.get("usage")),
        StreamAdapterKind::AnthropicMessagesSse => object(payload.get("message"))
            .and_then(|message| message.get("usage"))
            .or_else(|| payload.get("usage")),
        StreamAdapterKind::GeminiInteractionsSse => object(payload.get("interaction"))
            .and_then(|interaction| interaction.get("usage"))
            .or_else(|| payload.get("usage")),
        StreamAdapterKind::GeminiGenerateContentSse => payload.get("usageMetadata"),
    }
}

fn validate_usage_prompt(value: &Value, protocol: UsageProtocol) -> Result<(), CodecError> {
    let Some(object) = value.as_object() else {
        return Ok(());
    };
    let (reported_prompt, cache_read) = match protocol {
        UsageProtocol::Openai => {
            let details = object
                .get("prompt_tokens_details")
                .or_else(|| object.get("input_tokens_details"))
                .and_then(Value::as_object);
            (
                token(
                    object
                        .get("prompt_tokens")
                        .or_else(|| object.get("input_tokens")),
                ),
                details
                    .and_then(|details| token(details.get("cached_tokens")))
                    .or_else(|| token(object.get("cache_read_input_tokens"))),
            )
        }
        UsageProtocol::Anthropic => (
            token(
                object
                    .get("input_tokens")
                    .or_else(|| object.get("prompt_tokens")),
            ),
            token(object.get("cache_read_input_tokens")),
        ),
        UsageProtocol::Gemini => (
            token(
                object
                    .get("total_input_tokens")
                    .or_else(|| object.get("promptTokenCount")),
            ),
            token(object.get("cachedContentTokenCount")),
        ),
    };
    CanonicalUsage::uncached_input_tokens(reported_prompt, cache_read)
        .map(|_| ())
        .map_err(|_| CodecError::new(CodecReasonCode::MalformedProviderEvent))
}

fn canonical_event(event_type: CanonicalEventType) -> CanonicalEvent {
    CanonicalEvent {
        event_type,
        response_id: None,
        model: None,
        index: None,
        delta: None,
        call_id: None,
        name: None,
        arguments: None,
        finish_reason: None,
        usage: None,
        error_type: None,
        error_message: None,
    }
}

/// Decode the provider-specific JSON carried by one framed SSE event.
pub fn decode_stream_event(
    adapter: StreamAdapterKind,
    frame: &Value,
) -> Result<CodecOutput<Vec<CanonicalEvent>>, CodecError> {
    decode_stream_event_with_state(adapter, frame, None)
}

fn decode_stream_event_with_state(
    adapter: StreamAdapterKind,
    frame: &Value,
    source_identity: Option<&mut SourceIdentityState>,
) -> Result<CodecOutput<Vec<CanonicalEvent>>, CodecError> {
    let mut events = Vec::new();
    decode_stream_event_into(adapter, frame, source_identity, &mut events)?;
    Ok(CodecOutput::new(events))
}

fn decode_stream_event_into<S: CanonicalEventSink>(
    adapter: StreamAdapterKind,
    frame: &Value,
    source_identity: Option<&mut SourceIdentityState>,
    events: &mut S,
) -> Result<(), CodecError> {
    let frame_object = frame
        .as_object()
        .ok_or_else(|| CodecError::new(CodecReasonCode::MalformedProviderEvent))?;
    let (payload, marker) = payload_value(frame)?;
    let name = event_name(frame_object, &payload);
    let usage_protocol = match adapter {
        StreamAdapterKind::OpenaiChatSse | StreamAdapterKind::OpenaiResponsesSse => {
            UsageProtocol::Openai
        }
        StreamAdapterKind::AnthropicMessagesSse => UsageProtocol::Anthropic,
        StreamAdapterKind::GeminiInteractionsSse | StreamAdapterKind::GeminiGenerateContentSse => {
            UsageProtocol::Gemini
        }
    };
    if let Some(value) = stream_usage_value(adapter, &payload) {
        validate_usage_prompt(value, usage_protocol)?;
    }
    if marker.as_deref().is_some_and(is_openai_done) {
        if adapter == StreamAdapterKind::OpenaiChatSse {
            events.push(canonical_event(CanonicalEventType::ResponseComplete));
        }
        return Ok(());
    }
    match adapter {
        StreamAdapterKind::OpenaiChatSse => decode_openai_chat(frame_object, &payload, events),
        StreamAdapterKind::OpenaiResponsesSse => {
            decode_openai_responses(frame_object, &payload, events, source_identity)
        }
        StreamAdapterKind::AnthropicMessagesSse => decode_anthropic(frame_object, &payload, events),
        StreamAdapterKind::GeminiInteractionsSse => {
            decode_interactions(frame_object, &payload, events)
        }
        StreamAdapterKind::GeminiGenerateContentSse => {
            decode_generate_content(&payload, events, source_identity)
        }
    }
    let _ = name;
    Ok(())
}

fn decode_openai_chat<S: CanonicalEventSink>(
    frame: &Map<String, Value>,
    payload: &Map<String, Value>,
    events: &mut S,
) {
    if frame
        .get("data")
        .and_then(Value::as_str)
        .is_some_and(is_openai_done)
    {
        return;
    }
    if frame.get("event").and_then(Value::as_str) == Some("error") || payload.contains_key("error")
    {
        events.push(error_event(payload));
        return;
    }
    let choices = array(payload.get("choices"));
    if choices.is_none() || choices.is_some_and(Vec::is_empty) {
        if let Some(usage) = usage_from(payload.get("usage"), UsageProtocol::Openai) {
            events.push(CanonicalEvent {
                usage: Some(usage),
                ..canonical_event(CanonicalEventType::Usage)
            });
        }
        return;
    }
    let Some(choice) = choices
        .and_then(|items| items.first())
        .and_then(Value::as_object)
    else {
        return;
    };
    if let Some(delta) = choice.get("delta").and_then(Value::as_object) {
        if let Some(text) = string(delta.get("content"))
            && !text.is_empty()
        {
            events.push(CanonicalEvent {
                delta: Some(text),
                ..canonical_event(CanonicalEventType::TextDelta)
            });
        }
        if let Some(text) = string(delta.get("reasoning_content"))
            && !text.is_empty()
        {
            events.push(CanonicalEvent {
                delta: Some(text),
                ..canonical_event(CanonicalEventType::ReasoningDelta)
            });
        }
        if let Some(calls) = array(delta.get("tool_calls")) {
            for call in calls.iter().filter_map(Value::as_object) {
                let function = call.get("function").and_then(Value::as_object);
                let idx = index(call.get("index"));
                let call_id = string(call.get("id"));
                let name = function.and_then(|function| string(function.get("name")));
                let arguments = function.and_then(|function| string(function.get("arguments")));
                if call_id.is_some() || name.is_some() {
                    events.push(CanonicalEvent {
                        index: idx,
                        call_id: call_id.clone(),
                        name,
                        ..canonical_event(CanonicalEventType::ToolCallStart)
                    });
                }
                if arguments.is_some() {
                    events.push(CanonicalEvent {
                        index: idx,
                        call_id,
                        delta: arguments,
                        ..canonical_event(CanonicalEventType::ToolCallArgumentsDelta)
                    });
                }
            }
        }
    }
    if let Some(reason) = string(choice.get("finish_reason")) {
        events.push(CanonicalEvent {
            finish_reason: Some(reason),
            ..canonical_event(CanonicalEventType::ResponseComplete)
        });
    }
}

fn decode_openai_responses<S: CanonicalEventSink>(
    _frame: &Map<String, Value>,
    payload: &Map<String, Value>,
    events: &mut S,
    state: Option<&mut SourceIdentityState>,
) {
    let name = string(_frame.get("event"))
        .or_else(|| string(payload.get("type")))
        .unwrap_or_default();
    match name.as_str() {
        "response.created" => {
            let response = object(payload.get("response")).unwrap_or(payload);
            let mut event = canonical_event(CanonicalEventType::ResponseStart);
            event.response_id = string(response.get("id"));
            event.model = string(response.get("model"));
            events.push(event);
        }
        "response.output_text.delta"
        | "response.reasoning_summary_text.delta"
        | "response.reasoning_content.delta" => {
            let mut event = canonical_event(if name.contains("reasoning") {
                CanonicalEventType::ReasoningDelta
            } else {
                CanonicalEventType::TextDelta
            });
            event.delta = string(payload.get("delta"));
            if event.delta.is_some() {
                events.push(event);
            }
        }
        "response.output_item.added" => {
            if let Some(item) = object(payload.get("item"))
                && matches!(
                    item.get("type").and_then(Value::as_str),
                    Some("function_call" | "custom_tool_call")
                )
            {
                let item_id = string(item.get("id"));
                let invocation_id = string(item.get("call_id")).or_else(|| item_id.clone());
                if let (Some(state), Some(item_id), Some(invocation_id)) =
                    (state, item_id, invocation_id.clone())
                {
                    state.item_to_call.insert(item_id, invocation_id);
                }
                let mut event = canonical_event(CanonicalEventType::ToolCallStart);
                event.call_id = invocation_id;
                event.name = string(item.get("name"));
                events.push(event);
            }
        }
        "response.function_call_arguments.delta" | "response.custom_tool_call_input.delta" => {
            let mut event = canonical_event(CanonicalEventType::ToolCallArgumentsDelta);
            let item_id = string(payload.get("item_id"));
            event.call_id = item_id.as_ref().and_then(|item_id| {
                state
                    .as_deref()
                    .and_then(|state| state.item_to_call.get(item_id).cloned())
            });
            if event.call_id.is_none() {
                event.call_id = item_id;
            }
            event.delta = string(payload.get("delta"));
            if event.delta.is_some() {
                events.push(event);
            }
        }
        "response.output_item.done" => {
            if let Some(item) = object(payload.get("item"))
                && matches!(
                    item.get("type").and_then(Value::as_str),
                    Some("function_call" | "custom_tool_call")
                )
            {
                let item_id = string(item.get("id"));
                let invocation_id = string(item.get("call_id")).or_else(|| item_id.clone());
                if let (Some(state), Some(item_id), Some(invocation_id)) =
                    (state, item_id, invocation_id.clone())
                {
                    state.item_to_call.insert(item_id, invocation_id.clone());
                    if state.completed_calls.contains_key(&invocation_id) {
                        return;
                    }
                    state.completed_calls.insert(invocation_id, true);
                }
                let mut event = canonical_event(CanonicalEventType::ToolCallStop);
                event.call_id = invocation_id;
                event.name = string(item.get("name"));
                event.arguments =
                    string(item.get("arguments")).or_else(|| string(item.get("input")));
                events.push(event);
            }
        }
        "response.completed" | "response.incomplete" | "response.failed" => {
            let response = object(payload.get("response")).unwrap_or(payload);
            if let Some(usage) = usage_from(response.get("usage"), UsageProtocol::Openai) {
                events.push(CanonicalEvent {
                    usage: Some(usage),
                    ..canonical_event(CanonicalEventType::Usage)
                });
            }
            let mut event = canonical_event(if name == "response.completed" {
                CanonicalEventType::ResponseComplete
            } else {
                CanonicalEventType::ResponseIncomplete
            });
            event.finish_reason = Some(name.strip_prefix("response.").unwrap_or(&name).to_owned());
            events.push(event);
        }
        "error" => events.push(error_event(payload)),
        _ => {}
    }
}

fn decode_anthropic<S: CanonicalEventSink>(
    frame: &Map<String, Value>,
    payload: &Map<String, Value>,
    events: &mut S,
) {
    let name = string(frame.get("event"))
        .or_else(|| string(payload.get("type")))
        .unwrap_or_default();
    match name.as_str() {
        "message_start" => {
            let message = object(payload.get("message"));
            let mut event = canonical_event(CanonicalEventType::ResponseStart);
            if let Some(message) = message {
                event.response_id = string(message.get("id"));
                event.model = string(message.get("model"));
            }
            events.push(event);
            // `message_start` is the only frame carrying prompt/cache
            // counters; `message_delta` reports output tokens alone. Fold the
            // usage here or `input_tokens` stays unset for the whole stream.
            if let Some(usage) = message
                .and_then(|message| message.get("usage"))
                .and_then(|usage| usage_from(Some(usage), UsageProtocol::Anthropic))
            {
                events.push(CanonicalEvent {
                    usage: Some(usage),
                    ..canonical_event(CanonicalEventType::Usage)
                });
            }
        }
        "content_block_start" => {
            let mut event = canonical_event(CanonicalEventType::ContentStart);
            event.index = index(payload.get("index"));
            if let Some(block) = object(payload.get("content_block"))
                && block.get("type").and_then(Value::as_str) == Some("tool_use")
            {
                event.event_type = CanonicalEventType::ToolCallStart;
                event.call_id = string(block.get("id"));
                event.name = string(block.get("name"));
            }
            events.push(event);
        }
        "content_block_delta" => {
            let Some(delta) = object(payload.get("delta")) else {
                return;
            };
            let kind = delta
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut event = canonical_event(match kind {
                "text_delta" => CanonicalEventType::TextDelta,
                "thinking_delta" => CanonicalEventType::ReasoningDelta,
                "input_json_delta" => CanonicalEventType::ToolCallArgumentsDelta,
                _ => return,
            });
            event.index = index(payload.get("index"));
            event.delta = string(delta.get("text"))
                .or_else(|| string(delta.get("thinking")))
                .or_else(|| string(delta.get("partial_json")));
            events.push(event);
        }
        "content_block_stop" => {
            let mut event = canonical_event(CanonicalEventType::ContentStop);
            event.index = index(payload.get("index"));
            events.push(event);
        }
        "message_delta" => {
            let stop =
                object(payload.get("delta")).and_then(|delta| string(delta.get("stop_reason")));
            if let Some(usage) = usage_from(payload.get("usage"), UsageProtocol::Anthropic) {
                events.push(CanonicalEvent {
                    usage: Some(usage),
                    ..canonical_event(CanonicalEventType::Usage)
                });
            }
            if let Some(stop) = stop {
                events.push(CanonicalEvent {
                    finish_reason: Some(stop),
                    ..canonical_event(CanonicalEventType::ResponseComplete)
                });
            }
        }
        "message_stop" => events.push(canonical_event(CanonicalEventType::ResponseComplete)),
        "error" => events.push(error_event(payload)),
        _ => {}
    }
}

fn decode_interactions<S: CanonicalEventSink>(
    frame: &Map<String, Value>,
    payload: &Map<String, Value>,
    events: &mut S,
) {
    let name = string(frame.get("event"))
        .or_else(|| string(payload.get("event_type")))
        .unwrap_or_default();
    match name.as_str() {
        "interaction.created" => {
            let interaction = object(payload.get("interaction")).unwrap_or(payload);
            let mut event = canonical_event(CanonicalEventType::ResponseStart);
            event.response_id = string(interaction.get("id"));
            event.model = string(interaction.get("model"));
            events.push(event);
        }
        "step.start" => {
            let mut event = canonical_event(CanonicalEventType::ContentStart);
            event.index = index(payload.get("index"));
            if let Some(step) = object(payload.get("step"))
                && step.get("type").and_then(Value::as_str) == Some("function_call")
            {
                event.event_type = CanonicalEventType::ToolCallStart;
                event.call_id = string(step.get("id"));
                event.name = string(step.get("name"));
            }
            events.push(event);
        }
        "step.delta" => {
            let Some(delta) = object(payload.get("delta")) else {
                return;
            };
            let kind = delta
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut event = canonical_event(match kind {
                "text" => CanonicalEventType::TextDelta,
                "thought_summary" => CanonicalEventType::ReasoningDelta,
                "arguments_delta" => CanonicalEventType::ToolCallArgumentsDelta,
                _ => return,
            });
            event.index = index(payload.get("index"));
            event.delta = string(delta.get("text"))
                .or_else(|| {
                    object(delta.get("content")).and_then(|content| string(content.get("text")))
                })
                .or_else(|| string(delta.get("arguments")));
            events.push(event);
        }
        "step.stop" => {
            let mut event = canonical_event(CanonicalEventType::ContentStop);
            event.index = index(payload.get("index"));
            events.push(event);
        }
        "interaction.completed" => {
            let interaction = object(payload.get("interaction")).unwrap_or(payload);
            if let Some(usage) = usage_from(interaction.get("usage"), UsageProtocol::Gemini) {
                events.push(CanonicalEvent {
                    usage: Some(usage),
                    ..canonical_event(CanonicalEventType::Usage)
                });
            }
            let status = string(interaction.get("status"));
            events.push(CanonicalEvent {
                finish_reason: status.clone(),
                ..canonical_event(
                    if matches!(status.as_deref(), Some("completed" | "requires_action")) {
                        CanonicalEventType::ResponseComplete
                    } else {
                        CanonicalEventType::ResponseIncomplete
                    },
                )
            });
        }
        "error" => events.push(error_event(payload)),
        _ => {}
    }
}

fn decode_generate_content<S: CanonicalEventSink>(
    payload: &Map<String, Value>,
    events: &mut S,
    mut source_identity: Option<&mut SourceIdentityState>,
) {
    if let Some(candidate) = array(payload.get("candidates"))
        .and_then(|items| items.first())
        .and_then(Value::as_object)
        && let Some(parts) =
            object(candidate.get("content")).and_then(|content| array(content.get("parts")))
    {
        for part in parts.iter().filter_map(Value::as_object) {
            if let Some(text) = string(part.get("text")) {
                events.push(CanonicalEvent {
                    delta: Some(text),
                    ..canonical_event(
                        if part.get("thought").and_then(Value::as_bool) == Some(true) {
                            CanonicalEventType::ReasoningDelta
                        } else {
                            CanonicalEventType::TextDelta
                        },
                    )
                });
            }
            if let Some(call) = object(part.get("functionCall")) {
                // `generateContent` omits `id` on many `functionCall` parts.
                // The start and its argument delta must carry one identity:
                // the client encoder opens a separate tool item per identity,
                // so two identities here render one call as a name-only item
                // plus a nameless arguments-only item. The stream-scoped
                // counter keeps synthesized identities unique across frames,
                // not only within one part list.
                let call_id = string(call.get("id")).or_else(|| {
                    let state = source_identity.as_deref_mut()?;
                    let call_id = format!("call_eggpool_{}", state.next_synthetic_call);
                    state.next_synthetic_call += 1;
                    Some(call_id)
                });
                let mut start = canonical_event(CanonicalEventType::ToolCallStart);
                start.call_id = call_id.clone();
                start.name = string(call.get("name"));
                events.push(start);
                let mut args = canonical_event(CanonicalEventType::ToolCallArgumentsDelta);
                args.call_id = call_id;
                let arguments = string(call.get("args")).or_else(|| {
                    serde_json::to_string(call.get("args").unwrap_or(&Value::Null)).ok()
                });
                args.delta = arguments;
                events.push(args);
            }
        }
    }
    if let Some(usage) = usage_from(payload.get("usageMetadata"), UsageProtocol::Gemini) {
        events.push(CanonicalEvent {
            usage: Some(usage),
            ..canonical_event(CanonicalEventType::Usage)
        });
    }
    if let Some(candidate) = array(payload.get("candidates"))
        .and_then(|items| items.first())
        .and_then(Value::as_object)
        && let Some(reason) = string(candidate.get("finishReason"))
    {
        events.push(CanonicalEvent {
            finish_reason: Some(reason),
            ..canonical_event(
                if candidate.get("finishReason").and_then(Value::as_str) == Some("STOP") {
                    CanonicalEventType::ResponseComplete
                } else {
                    CanonicalEventType::ResponseIncomplete
                },
            )
        });
    }
}

fn error_event(payload: &Map<String, Value>) -> CanonicalEvent {
    let error = object(payload.get("error")).unwrap_or(payload);
    CanonicalEvent {
        error_type: bounded_string(error.get("type"), 256),
        error_message: bounded_string(error.get("message"), MAX_PROVIDER_ERROR_MESSAGE_BYTES),
        ..canonical_event(CanonicalEventType::Error)
    }
}

fn sse(event: Option<&str>, payload: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(event) = event {
        out.extend_from_slice(b"event: ");
        out.extend_from_slice(event.as_bytes());
        out.extend_from_slice(b"\n");
    }
    out.extend_from_slice(b"data: ");
    out.extend_from_slice(payload.to_string().as_bytes());
    out.extend_from_slice(b"\n\n");
    out
}

fn usage_value(usage: &CanonicalUsage, protocol: UsageProtocol) -> Value {
    let mut out = Map::new();
    match protocol {
        UsageProtocol::Openai => {
            let accounting = usage.accounting();
            put_token(&mut out, "prompt_tokens", usage.prompt_tokens_for_target());
            put_token(&mut out, "completion_tokens", usage.output_tokens);
            put_token(
                &mut out,
                "total_tokens",
                accounting.total_tokens.or(usage.total_tokens),
            );
            let mut details = Map::new();
            put_token(&mut details, "cached_tokens", usage.cache_read_input_tokens);
            put_token(
                &mut details,
                "cache_write_tokens",
                usage.cache_write_input_tokens,
            );
            if !details.is_empty() {
                out.insert("prompt_tokens_details".into(), Value::Object(details));
            }
        }
        UsageProtocol::Anthropic => {
            put_token(&mut out, "input_tokens", usage.input_tokens);
            put_token(&mut out, "output_tokens", usage.output_tokens);
            put_token(
                &mut out,
                "cache_read_input_tokens",
                usage.cache_read_input_tokens,
            );
            put_token(
                &mut out,
                "cache_creation_input_tokens",
                usage
                    .cache_write_input_tokens
                    .or(usage.cache_creation_input_tokens),
            );
        }
        UsageProtocol::Gemini => {
            let accounting = usage.accounting();
            put_token(
                &mut out,
                "total_input_tokens",
                usage.prompt_tokens_for_target(),
            );
            put_token(&mut out, "total_output_tokens", usage.output_tokens);
            put_token(
                &mut out,
                "total_tokens",
                accounting.total_tokens.or(usage.total_tokens),
            );
            put_token(
                &mut out,
                "cachedContentTokenCount",
                usage.cache_read_input_tokens,
            );
        }
    }
    Value::Object(out)
}

fn put_token(out: &mut Map<String, Value>, key: &str, value: Option<u64>) {
    if let Some(value) = value {
        out.insert(key.into(), Value::from(value));
    }
}

#[derive(Debug)]
struct ResponsesEncoderState {
    response_id: String,
    model: Option<String>,
    sequence_number: u64,
    next_output_index: usize,
    next_item_id: u64,
    active_message: Option<TranslatedMessageItem>,
    active_reasoning: Option<TranslatedReasoningItem>,
    active_tools: BTreeMap<String, TranslatedToolItem>,
    tool_kinds: BTreeMap<String, CanonicalToolKind>,
    index_to_call: BTreeMap<usize, String>,
    retained_bytes: usize,
    usage: Option<CanonicalUsage>,
    created: bool,
    terminal_emitted: bool,
}

#[derive(Debug)]
struct TranslatedMessageItem {
    id: String,
    output_index: usize,
    text: String,
}

#[derive(Debug)]
struct TranslatedReasoningItem {
    id: String,
    output_index: usize,
    text: String,
}

#[derive(Debug)]
struct TranslatedToolItem {
    item_id: String,
    call_id: String,
    name: String,
    output_index: usize,
    source_index: Option<usize>,
    arguments: String,
    tool_kind: CanonicalToolKind,
}

impl ResponsesEncoderState {
    fn new(tools: &[CanonicalTool]) -> Self {
        let serial = NEXT_TRANSLATED_RESPONSE_ID.fetch_add(1, Ordering::Relaxed);
        Self {
            response_id: format!("resp_eggpool_{serial}"),
            model: None,
            sequence_number: 0,
            next_output_index: 0,
            next_item_id: 0,
            active_message: None,
            active_reasoning: None,
            active_tools: BTreeMap::new(),
            tool_kinds: tools
                .iter()
                .map(|tool| (tool.name.clone(), tool.kind))
                .collect(),
            index_to_call: BTreeMap::new(),
            retained_bytes: 0,
            usage: None,
            created: false,
            terminal_emitted: false,
        }
    }

    fn item_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}_eggpool_{}", self.next_item_id);
        self.next_item_id = self.next_item_id.saturating_add(1);
        id
    }

    fn output_index(&mut self) -> usize {
        let index = self.next_output_index;
        self.next_output_index = self.next_output_index.saturating_add(1);
        index
    }

    fn frame(&mut self, name: &str, mut payload: Map<String, Value>) -> Vec<u8> {
        payload.insert("type".into(), Value::String(name.into()));
        payload.insert("sequence_number".into(), Value::from(self.sequence_number));
        self.sequence_number = self.sequence_number.saturating_add(1);
        sse(Some(name), &Value::Object(payload))
    }

    fn response_frame(&mut self, name: &str, mut payload: Map<String, Value>) -> Vec<u8> {
        payload.insert(
            "response_id".into(),
            Value::String(self.response_id.clone()),
        );
        self.frame(name, payload)
    }

    fn created_frame(&mut self) -> Vec<u8> {
        let mut response = Map::new();
        response.insert("id".into(), Value::String(self.response_id.clone()));
        response.insert("object".into(), Value::String("response".into()));
        response.insert("status".into(), Value::String("in_progress".into()));
        if let Some(model) = &self.model {
            response.insert("model".into(), Value::String(model.clone()));
        }
        self.created = true;
        let mut payload = Map::new();
        payload.insert("response".into(), Value::Object(response));
        self.frame("response.created", payload)
    }

    fn ensure_created(&mut self, model: Option<&str>) -> Vec<u8> {
        if self.model.is_none() {
            self.model = model.map(ToOwned::to_owned);
        }
        if self.created {
            Vec::new()
        } else {
            self.created_frame()
        }
    }

    fn check_append(&self, current_bytes: usize, delta: &str) -> Result<(), CodecError> {
        let next_item_bytes = current_bytes
            .checked_add(delta.len())
            .ok_or_else(|| CodecError::new(CodecReasonCode::ResourceLimitViolation))?;
        let next_total = self
            .retained_bytes
            .checked_add(delta.len())
            .ok_or_else(|| CodecError::new(CodecReasonCode::ResourceLimitViolation))?;
        if next_item_bytes > MAX_TRANSLATED_ITEM_BYTES || next_total > MAX_TRANSLATED_STREAM_BYTES {
            return Err(CodecError::new(CodecReasonCode::ResourceLimitViolation));
        }
        Ok(())
    }

    fn append(&mut self, current: &mut String, delta: &str) -> Result<(), CodecError> {
        self.check_append(current.len(), delta)?;
        current.push_str(delta);
        self.retained_bytes += delta.len();
        Ok(())
    }

    fn release(&mut self, bytes: usize) {
        self.retained_bytes = self.retained_bytes.saturating_sub(bytes);
    }
}

/// Stateful downstream stream encoder.  Chat and Messages retain their
/// historical per-event grammar; Responses owns lifecycle state so translated
/// streams contain complete message, reasoning, and function-call items.
pub struct ClientStreamEncoder {
    surface: ClientSurface,
    responses: Option<ResponsesEncoderState>,
    terminal: ClientTerminalState,
}

/// Terminal placement for the client grammars that end with a terminator
/// frame.
///
/// The canonical event stream is not a frame-for-frame transcript of any one
/// upstream dialect: an Anthropic upstream closes with `message_delta` and
/// then `message_stop`, and both decode to one terminal event, while an
/// OpenAI chat upstream reports its stop in a `finish_reason` chunk that can
/// precede the trailing usage frame. Encoding a terminator per event put two
/// `data: [DONE]` frames on one chat stream and a `message_delta` after
/// `message_stop`. The encoder therefore owns exactly one terminator per
/// stream: chat closes on its first terminal event, and Messages holds the stop
/// reason back until the final usage fact is known.
#[derive(Debug, Default)]
struct ClientTerminalState {
    emitted: bool,
    deferred_stop: Option<String>,
}

impl fmt::Debug for ClientStreamEncoder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientStreamEncoder")
            .field("surface", &self.surface)
            .field("responses", &self.responses.is_some())
            .finish()
    }
}

impl ClientStreamEncoder {
    #[must_use]
    pub fn new(surface: ClientSurface) -> Self {
        Self::new_with_tools(surface, &[])
    }

    #[must_use]
    pub fn new_with_tools(surface: ClientSurface, tools: &[CanonicalTool]) -> Self {
        Self {
            surface,
            responses: (surface == ClientSurface::Responses)
                .then(|| ResponsesEncoderState::new(tools)),
            terminal: ClientTerminalState::default(),
        }
    }

    pub fn encode(&mut self, event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
        match self.surface {
            ClientSurface::Responses => self.encode_responses(event),
            ClientSurface::ChatCompletions => self.encode_chat(event),
            ClientSurface::Messages => self.encode_messages(event),
        }
    }

    /// Close a deferred Messages terminator once the upstream stream ends.
    ///
    /// [`Self::encode`] holds the Messages stop reason back because
    /// `message_delta` must precede `message_stop` and a trailing usage frame
    /// can still arrive. End of stream is the last point at which no further
    /// frame can, so it is where a still-deferred terminator is emitted.
    pub fn flush(&mut self) -> Result<Vec<u8>, CodecError> {
        if self.surface != ClientSurface::Messages || self.terminal.emitted {
            return Ok(Vec::new());
        }
        let Some(stop_reason) = self.terminal.deferred_stop.take() else {
            return Ok(Vec::new());
        };
        self.terminal.emitted = true;
        Ok(anthropic_terminator(&stop_reason, None))
    }

    fn encode_chat(&mut self, event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
        // `data: [DONE]` closes the client stream, so nothing may follow it.
        if self.terminal.emitted {
            return Ok(Vec::new());
        }
        let bytes = encode_chat_event(event)?;
        if event.event_type == CanonicalEventType::ResponseComplete {
            self.terminal.emitted = true;
        }
        Ok(bytes)
    }

    fn encode_messages(&mut self, event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
        if self.terminal.emitted {
            return Ok(Vec::new());
        }
        match event.event_type {
            CanonicalEventType::ResponseComplete => {
                // Recorded rather than sent: `message_stop` has to be the last
                // frame and a usage frame can still follow the stop.
                if self.terminal.deferred_stop.is_none() {
                    self.terminal.deferred_stop =
                        Some(event.finish_reason.clone().unwrap_or_default());
                }
                Ok(Vec::new())
            }
            CanonicalEventType::Usage => {
                let Some(stop_reason) = self.terminal.deferred_stop.take() else {
                    return encode_anthropic_event(event);
                };
                // The grammar closes with one `message_delta` carrying the stop
                // reason and the final usage. The trailing usage frame merges
                // into it instead of arriving after `message_stop`.
                self.terminal.emitted = true;
                Ok(anthropic_terminator(&stop_reason, event.usage.as_ref()))
            }
            _ => encode_anthropic_event(event),
        }
    }

    fn encode_responses(&mut self, event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
        let state = self
            .responses
            .as_mut()
            .expect("Responses encoder has Responses state");
        if state.terminal_emitted {
            return Ok(Vec::new());
        }
        let mut out = state.ensure_created(event.model.as_deref());
        if let Some(usage) = &event.usage {
            state.usage = Some(usage.clone());
        }
        match event.event_type {
            CanonicalEventType::ResponseStart => {}
            CanonicalEventType::TextDelta => {
                state.close_reasoning(&mut out, "completed")?;
                if state.active_message.is_none() {
                    let item = TranslatedMessageItem {
                        id: state.item_id("msg"),
                        output_index: state.output_index(),
                        text: String::new(),
                    };
                    let mut payload = Map::new();
                    payload.insert("output_index".into(), Value::from(item.output_index));
                    payload.insert("item".into(), message_item(&item, "in_progress"));
                    out.extend(state.response_frame("response.output_item.added", payload));
                    state.active_message = Some(item);
                }
                let delta = event.delta.as_deref().unwrap_or_default();
                let (item_id, output_index) = {
                    let item_len = state
                        .active_message
                        .as_ref()
                        .expect("message item exists")
                        .text
                        .len();
                    state.check_append(item_len, delta)?;
                    let item = state.active_message.as_mut().expect("message item exists");
                    item.text.push_str(delta);
                    state.retained_bytes += delta.len();
                    (item.id.clone(), item.output_index)
                };
                let mut payload = Map::new();
                payload.insert("item_id".into(), Value::String(item_id));
                payload.insert("output_index".into(), Value::from(output_index));
                payload.insert("content_index".into(), Value::from(0));
                payload.insert("delta".into(), Value::String(delta.into()));
                out.extend(state.response_frame("response.output_text.delta", payload));
            }
            CanonicalEventType::ReasoningDelta => {
                state.close_message(&mut out, "completed")?;
                if state.active_reasoning.is_none() {
                    let item = TranslatedReasoningItem {
                        id: state.item_id("rs"),
                        output_index: state.output_index(),
                        text: String::new(),
                    };
                    let mut payload = Map::new();
                    payload.insert("output_index".into(), Value::from(item.output_index));
                    payload.insert("item".into(), reasoning_item(&item, "in_progress"));
                    out.extend(state.response_frame("response.output_item.added", payload));
                    state.active_reasoning = Some(item);
                }
                let delta = event.delta.as_deref().unwrap_or_default();
                let (item_id, output_index) = {
                    let item_len = state
                        .active_reasoning
                        .as_ref()
                        .expect("reasoning item exists")
                        .text
                        .len();
                    state.check_append(item_len, delta)?;
                    let item = state
                        .active_reasoning
                        .as_mut()
                        .expect("reasoning item exists");
                    item.text.push_str(delta);
                    state.retained_bytes += delta.len();
                    (item.id.clone(), item.output_index)
                };
                let mut payload = Map::new();
                payload.insert("item_id".into(), Value::String(item_id));
                payload.insert("output_index".into(), Value::from(output_index));
                payload.insert("summary_index".into(), Value::from(0));
                payload.insert("content_index".into(), Value::from(0));
                payload.insert("delta".into(), Value::String(delta.into()));
                out.extend(state.response_frame("response.reasoning_summary_text.delta", payload));
            }
            CanonicalEventType::ToolCallStart => {
                state.close_message(&mut out, "completed")?;
                state.close_reasoning(&mut out, "completed")?;
                let call_id = event.call_id.clone().unwrap_or_else(|| {
                    format!(
                        "call_eggpool_{}",
                        event.index.unwrap_or(state.next_item_id as usize)
                    )
                });
                if !state.active_tools.contains_key(&call_id) {
                    if state.active_tools.len() >= MAX_ACTIVE_TOOL_CALLS {
                        return Err(CodecError::new(CodecReasonCode::ResourceLimitViolation));
                    }
                    let item = TranslatedToolItem {
                        item_id: state.item_id("fc"),
                        call_id: call_id.clone(),
                        name: event.name.clone().unwrap_or_default(),
                        output_index: state.output_index(),
                        source_index: event.index,
                        arguments: String::new(),
                        tool_kind: state
                            .tool_kinds
                            .get(event.name.as_deref().unwrap_or_default())
                            .copied()
                            .unwrap_or_default(),
                    };
                    let mut payload = Map::new();
                    payload.insert("output_index".into(), Value::from(item.output_index));
                    payload.insert("item".into(), function_item(&item, "in_progress"));
                    out.extend(state.response_frame("response.output_item.added", payload));
                    if let Some(index) = event.index {
                        state.index_to_call.insert(index, call_id.clone());
                    }
                    state.active_tools.insert(call_id, item);
                }
            }
            CanonicalEventType::ToolCallArgumentsDelta => {
                let call_id = event
                    .call_id
                    .clone()
                    .or_else(|| {
                        event
                            .index
                            .and_then(|index| state.index_to_call.get(&index).cloned())
                    })
                    .unwrap_or_else(|| {
                        format!(
                            "call_eggpool_{}",
                            event.index.unwrap_or(state.next_item_id as usize)
                        )
                    });
                if !state.active_tools.contains_key(&call_id) {
                    if state.active_tools.len() >= MAX_ACTIVE_TOOL_CALLS {
                        return Err(CodecError::new(CodecReasonCode::ResourceLimitViolation));
                    }
                    let item = TranslatedToolItem {
                        item_id: state.item_id("fc"),
                        call_id: call_id.clone(),
                        name: String::new(),
                        output_index: state.output_index(),
                        source_index: event.index,
                        arguments: String::new(),
                        tool_kind: CanonicalToolKind::Function,
                    };
                    let mut payload = Map::new();
                    payload.insert("output_index".into(), Value::from(item.output_index));
                    payload.insert("item".into(), function_item(&item, "in_progress"));
                    out.extend(state.response_frame("response.output_item.added", payload));
                    state.active_tools.insert(call_id.clone(), item);
                }
                let delta = event.delta.as_deref().unwrap_or_default();
                let is_deferred = state
                    .active_tools
                    .get(&call_id)
                    .is_some_and(|item| item.tool_kind == CanonicalToolKind::DeferredSearch);
                let (item_id, output_index) = {
                    let item_len = state
                        .active_tools
                        .get(&call_id)
                        .expect("tool exists")
                        .arguments
                        .len();
                    state.check_append(item_len, delta)?;
                    let item = state.active_tools.get_mut(&call_id).expect("tool exists");
                    item.arguments.push_str(delta);
                    state.retained_bytes += delta.len();
                    (item.item_id.clone(), item.output_index)
                };
                // Deferred search has no portable argument-delta event; the
                // authoritative `tool_search_call` done item carries the
                // bounded `query`/`limit` object. Accumulate silently so
                // interleaved parallel calls stay keyed by source index/call
                // identity without inventing a delta grammar.
                if is_deferred {
                    return Ok(out);
                }
                let mut payload = Map::new();
                payload.insert("item_id".into(), Value::String(item_id));
                payload.insert("output_index".into(), Value::from(output_index));
                let event_name = if state
                    .active_tools
                    .get(&call_id)
                    .is_some_and(|item| item.tool_kind == CanonicalToolKind::Freeform)
                {
                    "response.custom_tool_call_input.delta"
                } else {
                    "response.function_call_arguments.delta"
                };
                payload.insert("delta".into(), Value::String(delta.into()));
                out.extend(state.response_frame(event_name, payload));
            }
            CanonicalEventType::ToolCallStop => {
                state.close_tool(
                    &mut out,
                    event.call_id.as_deref(),
                    event.arguments.as_deref(),
                    "completed",
                )?;
            }
            CanonicalEventType::ContentStop => {
                let call_id = event.index.and_then(|index| {
                    state
                        .active_tools
                        .values()
                        .find(|item| item.source_index == Some(index))
                        .map(|item| item.call_id.clone())
                });
                if let Some(call_id) = call_id {
                    state.close_tool(&mut out, Some(&call_id), None, "completed")?;
                }
            }
            CanonicalEventType::Usage => {}
            CanonicalEventType::ResponseComplete => {
                state.close_message(&mut out, "completed")?;
                state.close_reasoning(&mut out, "completed")?;
                state.close_all_tools(&mut out, "completed")?;
                state.emit_terminal(&mut out, "response.completed", "completed")?;
            }
            CanonicalEventType::ResponseIncomplete => {
                state.close_message(&mut out, "incomplete")?;
                state.close_reasoning(&mut out, "incomplete")?;
                state.close_all_tools(&mut out, "incomplete")?;
                let name = if event.finish_reason.as_deref() == Some("failed") {
                    "response.failed"
                } else {
                    "response.incomplete"
                };
                let status = if name == "response.failed" {
                    "failed"
                } else {
                    "incomplete"
                };
                state.emit_terminal(&mut out, name, status)?;
            }
            CanonicalEventType::Error => {
                state.close_message(&mut out, "incomplete")?;
                state.close_reasoning(&mut out, "incomplete")?;
                state.close_all_tools(&mut out, "incomplete")?;
                let mut error = Map::new();
                error.insert(
                    "type".into(),
                    Value::String(event.error_type.clone().unwrap_or_else(|| "error".into())),
                );
                error.insert(
                    "message".into(),
                    Value::String(event.error_message.clone().unwrap_or_default()),
                );
                let mut payload = Map::new();
                payload.insert("error".into(), Value::Object(error));
                out.extend(state.response_frame("error", payload));
                state.terminal_emitted = true;
            }
            _ => {}
        }
        Ok(out)
    }
}

impl ResponsesEncoderState {
    fn close_message(&mut self, out: &mut Vec<u8>, status: &str) -> Result<(), CodecError> {
        let Some(item) = self.active_message.take() else {
            return Ok(());
        };
        self.release(item.text.len());
        let mut payload = Map::new();
        payload.insert("output_index".into(), Value::from(item.output_index));
        payload.insert("item".into(), message_item(&item, status));
        out.extend(self.response_frame("response.output_item.done", payload));
        Ok(())
    }

    fn close_reasoning(&mut self, out: &mut Vec<u8>, status: &str) -> Result<(), CodecError> {
        let Some(item) = self.active_reasoning.take() else {
            return Ok(());
        };
        self.release(item.text.len());
        let mut payload = Map::new();
        payload.insert("output_index".into(), Value::from(item.output_index));
        payload.insert("item".into(), reasoning_item(&item, status));
        out.extend(self.response_frame("response.output_item.done", payload));
        Ok(())
    }

    fn close_tool(
        &mut self,
        out: &mut Vec<u8>,
        call_id: Option<&str>,
        complete_arguments: Option<&str>,
        status: &str,
    ) -> Result<(), CodecError> {
        let Some(key) = call_id else {
            return Ok(());
        };
        let Some(mut item) = self.active_tools.remove(key) else {
            return Ok(());
        };
        if let Some(arguments) = complete_arguments
            && item.arguments != arguments
        {
            self.release(item.arguments.len());
            item.arguments.clear();
            self.append(&mut item.arguments, arguments)?;
        }
        if item.tool_kind == CanonicalToolKind::Freeform {
            let input = unwrap_freeform_arguments(&item.arguments)?;
            self.release(item.arguments.len());
            self.check_append(0, &input)?;
            self.retained_bytes = self.retained_bytes.saturating_add(input.len());
            item.arguments = input;
        } else if item.tool_kind == CanonicalToolKind::DeferredSearch {
            // Reject malformed wrapper arguments rather than handing wrapper
            // JSON to Codex as if it were a valid native search call.
            let canonical = validate_deferred_stream_arguments(&item.arguments)?;
            self.release(item.arguments.len());
            self.check_append(0, &canonical)?;
            self.retained_bytes = self.retained_bytes.saturating_add(canonical.len());
            item.arguments = canonical;
        }
        self.release(item.arguments.len());
        if item.tool_kind != CanonicalToolKind::DeferredSearch {
            let mut delta = Map::new();
            delta.insert("item_id".into(), Value::String(item.item_id.clone()));
            delta.insert("output_index".into(), Value::from(item.output_index));
            let done_event = if item.tool_kind == CanonicalToolKind::Freeform {
                delta.insert("input".into(), Value::String(item.arguments.clone()));
                "response.custom_tool_call_input.done"
            } else {
                delta.insert("arguments".into(), Value::String(item.arguments.clone()));
                "response.function_call_arguments.done"
            };
            out.extend(self.response_frame(done_event, delta));
        }
        let mut payload = Map::new();
        payload.insert("output_index".into(), Value::from(item.output_index));
        payload.insert("item".into(), function_item(&item, status));
        out.extend(self.response_frame("response.output_item.done", payload));
        Ok(())
    }

    fn close_all_tools(&mut self, out: &mut Vec<u8>, status: &str) -> Result<(), CodecError> {
        let calls: Vec<String> = self.active_tools.keys().cloned().collect();
        for call_id in calls {
            self.close_tool(out, Some(&call_id), None, status)?;
        }
        Ok(())
    }

    fn emit_terminal(
        &mut self,
        out: &mut Vec<u8>,
        name: &str,
        status: &str,
    ) -> Result<(), CodecError> {
        if self.terminal_emitted {
            return Ok(());
        }
        let mut response = Map::new();
        response.insert("id".into(), Value::String(self.response_id.clone()));
        response.insert("object".into(), Value::String("response".into()));
        response.insert("status".into(), Value::String(status.into()));
        response.insert("output".into(), Value::Array(Vec::new()));
        response.insert(
            "usage".into(),
            self.usage
                .as_ref()
                .map(|usage| usage_value(usage, UsageProtocol::Openai))
                .unwrap_or(Value::Null),
        );
        if let Some(model) = &self.model {
            response.insert("model".into(), Value::String(model.clone()));
        }
        let mut payload = Map::new();
        payload.insert("response".into(), Value::Object(response));
        out.extend(self.frame(name, payload));
        self.terminal_emitted = true;
        Ok(())
    }
}

fn message_item(item: &TranslatedMessageItem, status: &str) -> Value {
    json!({
        "id": item.id,
        "type": "message",
        "role": "assistant",
        "status": status,
        "content": [{"type":"output_text","text":item.text,"annotations":[]}]
    })
}

fn reasoning_item(item: &TranslatedReasoningItem, status: &str) -> Value {
    json!({
        "id": item.id,
        "type": "reasoning",
        "status": status,
        "summary": [{"type":"summary_text","text":item.text}]
    })
}

fn function_item(item: &TranslatedToolItem, status: &str) -> Value {
    if item.tool_kind == CanonicalToolKind::Freeform {
        json!({
            "id": item.item_id,
            "type": "custom_tool_call",
            "call_id": item.call_id,
            "name": item.name,
            "input": item.arguments,
            "status": status
        })
    } else if item.tool_kind == CanonicalToolKind::DeferredSearch {
        // Authoritative completed item Codex needs. `call_id` and the
        // Responses item `id` stay distinct; arguments are the bounded
        // `query`/`limit` object, never wrapper JSON text. `in_progress`
        // creation carries an empty object per current Codex behavior.
        let arguments: Value = serde_json::from_str(&item.arguments)
            .ok()
            .filter(|value: &Value| value.is_object())
            .unwrap_or_else(|| json!({}));
        json!({
            "id": item.item_id,
            "type": "tool_search_call",
            "execution": "client",
            "call_id": item.call_id,
            "status": status,
            "arguments": arguments,
        })
    } else {
        json!({
            "id": item.item_id,
            "type": "function_call",
            "call_id": item.call_id,
            "name": item.name,
            "arguments": item.arguments,
            "status": status
        })
    }
}

fn validate_deferred_stream_arguments(arguments: &str) -> Result<String, CodecError> {
    crate::ir::validate_tool_search_arguments_string(arguments)
        .ok_or_else(|| CodecError::new(CodecReasonCode::MalformedProviderEvent))
}

fn unwrap_freeform_arguments(arguments: &str) -> Result<String, CodecError> {
    let value: Value = serde_json::from_str(arguments)
        .map_err(|_| CodecError::new(CodecReasonCode::MalformedProviderEvent))?;
    value
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| object.get("input"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| CodecError::new(CodecReasonCode::MalformedProviderEvent))
}

/// Encode a canonical event to one of the three public client SSE grammars.
pub fn encode_client_event(
    client: ClientSurface,
    event: &CanonicalEvent,
) -> Result<Vec<u8>, CodecError> {
    let bytes = match client {
        ClientSurface::ChatCompletions => encode_chat_event(event),
        ClientSurface::Responses => encode_responses_event(event),
        ClientSurface::Messages => encode_anthropic_event(event),
    }?;
    Ok(bytes)
}

/// The closing Messages pair: `message_delta` with the recorded stop reason
/// and, when known, the final usage, then `message_stop`.
fn anthropic_terminator(stop_reason: &str, usage: Option<&CanonicalUsage>) -> Vec<u8> {
    let usage = usage.map_or(Value::Object(Map::new()), |usage| {
        usage_value(usage, UsageProtocol::Anthropic)
    });
    let mut delta = Map::new();
    if !stop_reason.is_empty() {
        delta.insert("stop_reason".into(), Value::String(stop_reason.into()));
    }
    [
        sse(
            Some("message_delta"),
            &json!({"type":"message_delta","delta":Value::Object(delta),"usage":usage}),
        ),
        sse(Some("message_stop"), &json!({"type":"message_stop"})),
    ]
    .concat()
}

fn encode_chat_event(event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
    if event.event_type == CanonicalEventType::ResponseComplete {
        return Ok(b"data: [DONE]\n\n".to_vec());
    }
    let mut delta = Map::new();
    match event.event_type {
        CanonicalEventType::TextDelta => {
            delta.insert(
                "content".into(),
                Value::String(event.delta.clone().unwrap_or_default()),
            );
        }
        CanonicalEventType::ReasoningDelta => {
            delta.insert(
                "reasoning_content".into(),
                Value::String(event.delta.clone().unwrap_or_default()),
            );
        }
        CanonicalEventType::ToolCallStart => {
            delta.insert("tool_calls".into(), json!([{"index":event.index.unwrap_or(0),"id":event.call_id.clone().unwrap_or_default(),"type":"function","function":{"name":event.name.clone().unwrap_or_default(),"arguments":""}}]));
        }
        CanonicalEventType::ToolCallArgumentsDelta => {
            delta.insert("tool_calls".into(), json!([{"index":event.index.unwrap_or(0),"function":{"arguments":event.delta.clone().unwrap_or_default()}}]));
        }
        CanonicalEventType::Usage => {}
        CanonicalEventType::ResponseIncomplete => {}
        CanonicalEventType::Error => {}
        _ => {}
    }
    let mut choice = Map::new();
    choice.insert("index".into(), Value::from(event.index.unwrap_or(0)));
    choice.insert("delta".into(), Value::Object(delta));
    choice.insert(
        "finish_reason".into(),
        event
            .finish_reason
            .clone()
            .map_or(Value::Null, Value::String),
    );
    let mut payload = Map::new();
    payload.insert(
        "id".into(),
        Value::String(event.response_id.clone().unwrap_or_default()),
    );
    payload.insert(
        "object".into(),
        Value::String("chat.completion.chunk".into()),
    );
    payload.insert(
        "model".into(),
        Value::String(event.model.clone().unwrap_or_default()),
    );
    payload.insert("choices".into(), Value::Array(vec![Value::Object(choice)]));
    if event.event_type == CanonicalEventType::Usage
        && let Some(usage) = &event.usage
    {
        payload.insert("usage".into(), usage_value(usage, UsageProtocol::Openai));
    }
    Ok(sse(None, &Value::Object(payload)))
}

fn encode_responses_event(event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
    let (name, payload) = match event.event_type {
        CanonicalEventType::ResponseComplete => (
            "response.completed",
            json!({"type":"response.completed","response":{"id":event.response_id.clone().unwrap_or_default(),"status":"completed","usage":event.usage.as_ref().map(|u| usage_value(u, UsageProtocol::Openai))}}),
        ),
        CanonicalEventType::ResponseIncomplete => (
            "response.incomplete",
            json!({"type":"response.incomplete","response":{"id":event.response_id.clone().unwrap_or_default(),"status":event.finish_reason.clone().unwrap_or_else(|| "incomplete".into())}}),
        ),
        CanonicalEventType::Error => (
            "error",
            json!({"type":"error","error":{"type":event.error_type.clone().unwrap_or_else(|| "error".into()),"message":event.error_message.clone().unwrap_or_default()}}),
        ),
        CanonicalEventType::TextDelta => (
            "response.output_text.delta",
            json!({"type":"response.output_text.delta","delta":event.delta.clone().unwrap_or_default()}),
        ),
        CanonicalEventType::ReasoningDelta => (
            "response.reasoning_summary_text.delta",
            json!({"type":"response.reasoning_summary_text.delta","delta":event.delta.clone().unwrap_or_default()}),
        ),
        CanonicalEventType::ToolCallStart => (
            "response.output_item.added",
            json!({"type":"response.output_item.added","item":{"type":"function_call","call_id":event.call_id.clone().unwrap_or_default(),"name":event.name.clone().unwrap_or_default(),"arguments":""}}),
        ),
        CanonicalEventType::ToolCallArgumentsDelta => (
            "response.function_call_arguments.delta",
            json!({"type":"response.function_call_arguments.delta","item_id":event.call_id.clone().unwrap_or_default(),"delta":event.delta.clone().unwrap_or_default()}),
        ),
        // The production Responses codec has no client event for a tool-call
        // stop; the provider's output-item completion is not synthesized.
        CanonicalEventType::ToolCallStop => return Ok(Vec::new()),
        CanonicalEventType::Usage => return Ok(Vec::new()),
        _ => return Ok(Vec::new()),
    };
    Ok(sse(Some(name), &payload))
}

fn encode_anthropic_event(event: &CanonicalEvent) -> Result<Vec<u8>, CodecError> {
    let (name, payload) = match event.event_type {
        CanonicalEventType::ResponseComplete => ("message_stop", json!({"type":"message_stop"})),
        CanonicalEventType::TextDelta => (
            "content_block_delta",
            json!({"type":"content_block_delta","index":event.index.unwrap_or(0),"delta":{"type":"text_delta","text":event.delta.clone().unwrap_or_default()}}),
        ),
        CanonicalEventType::ReasoningDelta => (
            "content_block_delta",
            json!({"type":"content_block_delta","index":event.index.unwrap_or(0),"delta":{"type":"thinking_delta","thinking":event.delta.clone().unwrap_or_default()}}),
        ),
        CanonicalEventType::ToolCallArgumentsDelta => (
            "content_block_delta",
            json!({"type":"content_block_delta","index":event.index.unwrap_or(0),"delta":{"type":"input_json_delta","partial_json":event.delta.clone().unwrap_or_default()}}),
        ),
        CanonicalEventType::Usage => {
            return Ok(sse(
                Some("message_delta"),
                &json!({"type":"message_delta","usage":event.usage.as_ref().map(|usage| usage_value(usage, UsageProtocol::Anthropic)).unwrap_or(Value::Object(Map::new()))}),
            ));
        }
        // The production Python Messages codec emits generic canonical event
        // names for structural events it does not specialize. Keep this
        // cross-surface encoder byte-for-byte compatible with that public
        // behavior; native Anthropic frames are decoded above, not synthesized
        // here from a richer private event grammar.
        CanonicalEventType::ToolCallStart => {
            return Ok(sse(
                Some("tool_call_start"),
                &json!({"type":"tool_call_start"}),
            ));
        }
        CanonicalEventType::ContentStart => {
            return Ok(sse(Some("content_start"), &json!({"type":"content_start"})));
        }
        CanonicalEventType::ContentStop => {
            return Ok(sse(Some("content_stop"), &json!({"type":"content_stop"})));
        }
        CanonicalEventType::ToolCallStop => {
            return Ok(sse(
                Some("tool_call_stop"),
                &json!({"type":"tool_call_stop"}),
            ));
        }
        _ => {
            let name = canonical_event_name(event.event_type);
            return Ok(sse(Some(name), &json!({"type":name})));
        }
    };
    Ok(sse(Some(name), &payload))
}

fn canonical_event_name(event_type: CanonicalEventType) -> &'static str {
    match event_type {
        CanonicalEventType::ResponseStart => "response_start",
        CanonicalEventType::ContentStart => "content_start",
        CanonicalEventType::TextDelta => "text_delta",
        CanonicalEventType::ReasoningStart => "reasoning_start",
        CanonicalEventType::ReasoningDelta => "reasoning_delta",
        CanonicalEventType::ReasoningStop => "reasoning_stop",
        CanonicalEventType::ToolCallStart => "tool_call_start",
        CanonicalEventType::ToolCallArgumentsDelta => "tool_call_arguments_delta",
        CanonicalEventType::ToolCallStop => "tool_call_stop",
        CanonicalEventType::ContentStop => "content_stop",
        CanonicalEventType::Usage => "usage",
        CanonicalEventType::ResponseComplete => "response_complete",
        CanonicalEventType::ResponseIncomplete => "response_incomplete",
        CanonicalEventType::Error => "error",
    }
}

impl fmt::Display for TerminalEvidence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}", self)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CanonicalEvent, CanonicalEventType, ClientStreamEncoder, ClientSurface, StreamAdapterKind,
        StreamEventDecoder, StreamTerminalOutcome, TerminalEvidence, canonical_event,
    };
    use crate::ir::CanonicalUsage;

    #[test]
    fn anthropic_message_start_prompt_usage_is_not_dropped_or_double_counted() {
        // `message_start` is the only frame that carries prompt/cache
        // counters, while `message_delta` restates the prompt alongside the
        // grown completion count. The folded total must be the reported
        // value, never the sum of both frames.
        let source = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg-1\",\"model\":\"m\",",
            "\"usage\":{\"input_tokens\":42,\"cache_read_input_tokens\":7}}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},",
            "\"usage\":{\"input_tokens\":42,\"output_tokens\":9}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        let mut decoder = StreamEventDecoder::new(StreamAdapterKind::AnthropicMessagesSse);
        decoder.push(source.as_bytes()).expect("legal stream");
        let summary = decoder.finalize().expect("finalize");
        assert_eq!(summary.outcome, StreamTerminalOutcome::Success);
        let usage: CanonicalUsage = summary.usage.expect("usage folded from message_start");
        assert_eq!(usage.input_tokens, Some(42), "prompt tokens must survive");
        assert_eq!(
            usage.output_tokens,
            Some(9),
            "completion count must not be summed"
        );
        assert_eq!(usage.cache_read_input_tokens, Some(7));
    }

    #[test]
    fn empty_data_buffer_is_a_no_op_frame_not_a_malformed_event() {
        let source = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data:\n\n",
            "data: \n\n",
            "data: [DONE]\n\n",
            "data:\n\n",
        );
        let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiChatSse);
        let events = decoder.push(source.as_bytes()).expect("legal stream");
        let summary = decoder.finalize().expect("finalize");
        assert_eq!(summary.outcome, StreamTerminalOutcome::Success);
        assert_eq!(summary.evidence, Some(TerminalEvidence::OpenaiDone));
        // An empty keep-alive after the sentinel is not post-terminal data.
        assert_eq!(summary.parser_error_count, 0);
        assert_eq!(
            events.iter().filter(|event| event.delta.is_some()).count(),
            1
        );
    }

    fn canonical_text() -> CanonicalEvent {
        CanonicalEvent {
            delta: Some("hi".into()),
            ..canonical_event(CanonicalEventType::TextDelta)
        }
    }

    fn canonical_response_complete(finish_reason: Option<&str>) -> CanonicalEvent {
        CanonicalEvent {
            finish_reason: finish_reason.map(str::to_owned),
            ..canonical_event(CanonicalEventType::ResponseComplete)
        }
    }

    fn canonical_usage() -> CanonicalEvent {
        CanonicalEvent {
            usage: Some(CanonicalUsage {
                input_tokens: Some(2),
                output_tokens: Some(3),
                ..CanonicalUsage::default()
            }),
            ..canonical_event(CanonicalEventType::Usage)
        }
    }

    #[test]
    fn native_responses_observation_tolerates_the_same_empty_data_keep_alive() {
        let source = concat!(
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n\n",
            "data:\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":2}}}\n\n",
        );
        let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
        decoder
            .observe_native_push(source.as_bytes())
            .expect("native observation");
        let summary = decoder.finalize_observed().expect("native finalize");
        assert_eq!(summary.outcome, StreamTerminalOutcome::Success);
        assert_eq!(summary.evidence, Some(TerminalEvidence::ResponsesCompleted));
    }

    #[test]
    fn trailing_space_after_the_done_sentinel_is_observed_as_a_terminal() {
        let source = "data: [DONE] \n\n";
        let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiChatSse);
        let _ = decoder.push(source.as_bytes()).expect("done sentinel");
        let summary = decoder.finalize().expect("finalize");
        assert_eq!(summary.outcome, StreamTerminalOutcome::Success);
        assert_eq!(summary.evidence, Some(TerminalEvidence::OpenaiDone));
    }

    #[test]
    fn native_observation_matches_public_responses_terminal_and_usage_state() {
        let source = concat!(
            "event: response.future_event\n",
            "data: {\"type\":\"response.future_event\",\"future\":true}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"hello\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":2,\"output_tokens\":3}}}\n\n",
        );
        let mut public = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
        let mut native = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
        for chunk in source.as_bytes().chunks(7) {
            let _ = public.push(chunk).expect("public decoder");
            native.observe_native_push(chunk).expect("native observer");
        }
        let public_summary = public.finalize().expect("public finalize");
        let native_summary = native.finalize_observed().expect("native finalize");
        assert_eq!(public_summary.outcome, StreamTerminalOutcome::Success);
        assert_eq!(native_summary, public_summary);
    }

    #[test]
    fn native_observation_never_costs_the_caller_its_bytes() {
        // The observation contract is "caller-owned bytes, kernel-observed
        // facts". A frame the decoder does not model must not be reported as a
        // parse error, and a parse error must not abort observation: the caller
        // forwards its chunk either way, so propagating the failure here
        // discarded a valid chunk of a live client stream.
        let unknown_event = concat!(
            "event: response.future_event\n",
            "data: {not json at all\n\n",
        );
        let mut observer = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
        for chunk in unknown_event.as_bytes().chunks(5) {
            assert!(
                observer.observe_native_push(chunk).is_ok(),
                "an unmodelled frame must not abort observation"
            );
        }
        let observed = observer.finalize_observed().expect("finalize");
        assert_eq!(
            observed.parser_error_count, 0,
            "no parse error for an unknown frame"
        );
        assert!(observed.saw_payload, "an unmodelled frame is still payload");
    }

    #[test]
    fn native_observation_still_reports_a_malformed_terminal_frame() {
        // Skipping frames that cannot carry an observation must not hide a
        // broken terminal: a `response.completed` frame whose payload cannot be
        // read is still classified as malformed.
        let source = concat!("event: response.completed\n", "data: {{{not json\n\n",);
        let mut observer = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
        assert!(observer.observe_native_push(source.as_bytes()).is_ok());
        let observed = observer.finalize_observed().expect("finalize");
        assert_eq!(observed.outcome, StreamTerminalOutcome::Malformed);
        assert!(observed.parser_error_count > 0);
    }

    #[test]
    fn a_function_call_without_a_source_id_keeps_one_identity_across_events() {
        // `generateContent` omits `id` on many `functionCall` parts. The client
        // encoder opens one tool item per identity, so two identities here
        // rendered one call as a name-only item plus a nameless
        // arguments-only item. Both events must agree on one identity, and the
        // identity has to stay unique across frames.
        let first = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"lookup\",\"args\":{\"city\":\"Zürich\"}}}]}}]}\n\n";
        let second = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"other\",\"args\":{}}}]}}]}\n\n";
        let mut decoder = StreamEventDecoder::new(StreamAdapterKind::GeminiGenerateContentSse);
        let mut events = Vec::new();
        events.extend(decoder.push(first.as_bytes()).expect("first frame"));
        events.extend(decoder.push(second.as_bytes()).expect("second frame"));
        let identities: Vec<Option<String>> = events
            .iter()
            .filter(|event| {
                matches!(
                    event.event_type,
                    CanonicalEventType::ToolCallStart | CanonicalEventType::ToolCallArgumentsDelta
                )
            })
            .map(|event| event.call_id.clone())
            .collect();
        assert_eq!(identities.len(), 4, "one start and one delta per call");
        assert!(
            identities.iter().all(|id| id.is_some()),
            "every call has an identity"
        );
        assert_eq!(identities[0], identities[1], "one call, one identity");
        assert_eq!(identities[2], identities[3], "one call, one identity");
        assert_ne!(
            identities[0], identities[2],
            "two calls in different frames are distinct"
        );

        // The client view is the invariant that matters: two function-call
        // items, each with a name and arguments.
        let mut encoder = ClientStreamEncoder::new(ClientSurface::Responses);
        let mut out = Vec::new();
        for event in &events {
            out.extend(encoder.encode(event).expect("encode"));
        }
        let text = String::from_utf8(out).expect("utf-8 client stream");
        let function_calls = text.matches("\"type\":\"function_call\"").count();
        assert_eq!(
            function_calls, 2,
            "one output item per source call, not per event: {text}"
        );
    }

    #[test]
    fn chat_and_messages_encode_exactly_one_terminator() {
        // An Anthropic upstream closes with `message_delta` and then
        // `message_stop`, and both decode to one terminal event. Encoding per
        // event produced two `data: [DONE]` frames on one chat stream and two
        // `message_stop` frames on a Messages stream.
        let chat_events = vec![
            canonical_text(),
            canonical_response_complete(Some("end_turn")),
            canonical_usage(),
            canonical_response_complete(None),
        ];
        let mut chat = ClientStreamEncoder::new(ClientSurface::ChatCompletions);
        let mut chat_bytes = Vec::new();
        for event in &chat_events {
            chat_bytes.extend(chat.encode(event).expect("chat encode"));
        }
        let chat_text = String::from_utf8(chat_bytes).expect("utf-8 chat stream");
        assert_eq!(
            chat_text.matches("data: [DONE]").count(),
            1,
            "one [DONE] per chat stream: {chat_text}"
        );

        let mut messages = ClientStreamEncoder::new(ClientSurface::Messages);
        let mut messages_bytes = Vec::new();
        for event in &chat_events {
            messages_bytes.extend(messages.encode(event).expect("messages encode"));
        }
        messages_bytes.extend(messages.flush().expect("messages flush"));
        let messages_text = String::from_utf8(messages_bytes).expect("utf-8 messages stream");
        assert_eq!(
            messages_text.matches("\"type\":\"message_stop\"").count(),
            1,
            "one message_stop per messages stream: {messages_text}"
        );
        // `message_delta` carries the stop reason and must precede the stop.
        let delta_at = messages_text
            .find("\"type\":\"message_delta\"")
            .expect("message_delta");
        let stop_at = messages_text
            .find("\"type\":\"message_stop\"")
            .expect("message_stop");
        assert!(delta_at < stop_at, "message_delta precedes message_stop");
    }

    #[test]
    fn messages_merges_a_trailing_usage_frame_into_the_terminator() {
        // An OpenAI chat upstream reports its stop in a `finish_reason` chunk
        // that can precede the trailing usage frame, which used to put
        // `message_delta` after `message_stop`.
        let mut messages = ClientStreamEncoder::new(ClientSurface::Messages);
        let mut bytes = messages
            .encode(&canonical_response_complete(Some("stop")))
            .expect("stop encode")
            .to_vec();
        bytes.extend(messages.encode(&canonical_usage()).expect("usage encode"));
        bytes.extend(messages.flush().expect("flush"));
        let text = String::from_utf8(bytes).expect("utf-8");
        assert_eq!(text.matches("\"type\":\"message_delta\"").count(), 1);
        assert_eq!(text.matches("\"type\":\"message_stop\"").count(), 1);
        let delta_at = text
            .find("\"type\":\"message_delta\"")
            .expect("message_delta");
        let stop_at = text
            .find("\"type\":\"message_stop\"")
            .expect("message_stop");
        assert!(delta_at < stop_at, "usage merges into the closing frame");
        assert!(
            text.contains("\"output_tokens\":3"),
            "the observed usage reaches the client: {text}"
        );
    }

    #[test]
    fn a_deferred_terminator_is_released_at_end_of_stream() {
        // No usage frame follows this terminal, so end of stream is the only
        // point at which the deferred pair can be emitted.
        let mut messages = ClientStreamEncoder::new(ClientSurface::Messages);
        let bytes = messages.encode(&canonical_text()).expect("text encode");
        assert!(
            bytes.is_empty() || !String::from_utf8_lossy(&bytes).contains("message_stop"),
            "nothing may close the stream before end of stream"
        );
        let terminal = messages
            .encode(&canonical_response_complete(Some("end_turn")))
            .expect("terminal encode");
        assert!(terminal.is_empty(), "the terminator is deferred");
        let flushed = messages.flush().expect("flush");
        assert!(String::from_utf8_lossy(&flushed).contains("message_stop"));
        assert!(
            messages.flush().expect("second flush").is_empty(),
            "one terminator per stream"
        );
    }
}
