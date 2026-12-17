use eggpool::wire::ir::{CanonicalEventType, ClientSurface};
use eggpool::wire::{
    ClientStreamEncoder, SseDecoder, StreamAdapterKind, StreamEventDecoder, StreamTerminalOutcome,
    TerminalEvidence, UsageProtocol, WireCodec, encode_client_event, normalize_usage,
};
use serde_json::{Value, json};

const W011_SSE_UTF8_OBSERVATIONS: &str =
    include_str!("../../tests/fixtures/wire/stream-utf8-observations.json");

fn fixture(profile: StreamAdapterKind) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut record = |event: Option<&str>, value: Value| {
        if let Some(event) = event {
            bytes.extend_from_slice(format!("event: {event}\n").as_bytes());
        }
        bytes.extend_from_slice(b"id: fixture\n: comment\n");
        if value == Value::String("[DONE]".into()) {
            bytes.extend_from_slice(b"data: [DONE]\n\n");
        } else {
            bytes.extend_from_slice(b"data: ");
            bytes.extend_from_slice(value.to_string().as_bytes());
            bytes.extend_from_slice(b"\n\n");
        }
    };
    match profile {
        StreamAdapterKind::OpenaiChatSse => {
            record(
                None,
                json!({"id":"chat","model":"m","choices":[{"delta":{"content":"hi"},"finish_reason":null}]}),
            );
            record(
                None,
                json!({"id":"chat","choices":[{"delta":{},"finish_reason":"stop"}]}),
            );
            record(None, Value::String("[DONE]".into()));
        }
        StreamAdapterKind::OpenaiResponsesSse => {
            record(
                Some("response.created"),
                json!({"type":"response.created","response":{"id":"r","model":"m"}}),
            );
            record(
                Some("response.output_text.delta"),
                json!({"type":"response.output_text.delta","delta":"hi"}),
            );
            record(
                Some("response.completed"),
                json!({"type":"response.completed","response":{"id":"r","usage":{"input_tokens":2,"output_tokens":1,"total_tokens":3}}}),
            );
        }
        StreamAdapterKind::AnthropicMessagesSse => {
            record(
                Some("message_start"),
                json!({"type":"message_start","message":{"id":"a","model":"m"}}),
            );
            record(
                Some("content_block_delta"),
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}),
            );
            record(
                Some("message_delta"),
                json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}),
            );
            record(Some("message_stop"), json!({"type":"message_stop"}));
        }
        StreamAdapterKind::GeminiInteractionsSse => {
            record(
                Some("interaction.created"),
                json!({"event_type":"interaction.created","interaction":{"id":"i","model":"m"}}),
            );
            record(
                Some("step.delta"),
                json!({"event_type":"step.delta","delta":{"type":"text","text":"hi"}}),
            );
            record(
                Some("interaction.completed"),
                json!({"event_type":"interaction.completed","interaction":{"status":"completed","usage":{"total_input_tokens":2,"total_output_tokens":1,"total_tokens":3}}}),
            );
        }
        StreamAdapterKind::GeminiGenerateContentSse => {
            record(
                None,
                json!({"candidates":[{"content":{"parts":[{"text":"hi"}]}}]}),
            );
            record(
                None,
                json!({"candidates":[{"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":2,"candidatesTokenCount":1,"totalTokenCount":3}}),
            );
        }
    }
    bytes
}

// `as_chunks` is newer than the Rust 1.85 MSRV; retain the equivalent
// `chunks_exact` fixture operation while the project supports that MSRV.
#[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
fn hex_bytes(value: &str) -> Vec<u8> {
    assert_eq!(value.len() % 2, 0);
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16).expect("hex digit");
            let low = (pair[1] as char).to_digit(16).expect("hex digit");
            ((high << 4) | low) as u8
        })
        .collect()
}

fn frame_projection(frames: &[eggpool::wire::SseFrame]) -> Value {
    json!(
        frames
            .iter()
            .map(|frame| {
                json!({
                        "event": frame.event,
                    "data": frame.data,
                    "fields": frame.fields,
                    "is_comment_only": frame.is_comment_only,
                })
            })
            .collect::<Vec<_>>()
    )
}

fn assert_sse_observation(input: &[u8], expected: &Value, mode: &str) {
    let mut decoder = SseDecoder::default();
    let mut frames = Vec::new();
    match mode {
        "whole" => frames.extend(decoder.feed(input).expect("whole feed")),
        "one_byte" => {
            for byte in input {
                frames.extend(decoder.feed(std::slice::from_ref(byte)).expect("one byte"));
            }
        }
        "every_split_point" => {
            for split in 1..input.len() {
                let mut split_decoder = SseDecoder::default();
                let mut split_frames = split_decoder.feed(&input[..split]).expect("split prefix");
                split_frames.extend(split_decoder.feed(&input[split..]).expect("split suffix"));
                let split_result = split_decoder.finish().expect("split EOF");
                split_frames.extend(split_result.frames);
                assert_eq!(
                    frame_projection(&split_frames),
                    expected["frames"],
                    "split point {split}"
                );
                assert_eq!(
                    split_result.invalid_utf8_replacements,
                    expected["invalid_utf8_replacements"].as_u64().unwrap() as usize,
                    "split point {split} replacement count"
                );
            }
            return;
        }
        other => panic!("unknown W011 feed mode: {other}"),
    }
    let result = decoder.finish().expect("EOF");
    frames.extend(result.frames);
    assert_eq!(frame_projection(&frames), expected["frames"]);
    assert_eq!(
        frames.len(),
        expected["frame_count"].as_u64().unwrap() as usize
    );
    assert_eq!(
        result.invalid_utf8_replacements,
        expected["invalid_utf8_replacements"].as_u64().unwrap() as usize
    );
    assert_eq!(result.incomplete_frame, expected["incomplete_frame"]);
    assert_eq!(
        result.discarded_frame_count,
        expected["discarded_frame_count"].as_u64().unwrap() as usize
    );
}

#[test]
fn sse_framing_is_chunk_boundary_independent_for_lf_crlf_multiline_and_utf8() {
    let source = b": comment\r\nevent: fixture\r\nid: id-1\r\ndata: first\r\ndata: second \xF0\x9F\x8C\x8D\r\n\r\n";
    let mut whole = SseDecoder::default();
    let expected = whole.feed(source).unwrap();
    let mut split = SseDecoder::default();
    let mut actual = Vec::new();
    for byte in source {
        actual.extend(split.feed(std::slice::from_ref(byte)).unwrap());
    }
    actual.extend(split.finish().unwrap().frames);
    assert_eq!(expected, actual);
    assert_eq!(actual[0].event.as_deref(), Some("fixture"));
    assert_eq!(actual[0].data, "first\nsecond 🌍");
    assert!(!actual[0].is_comment_only);
    assert!(
        actual[0]
            .fields
            .iter()
            .any(|(name, value)| name == "id" && value == "id-1")
    );
}

#[test]
fn python_w011_utf8_observations_match_rust_for_all_feed_modes() {
    let observations: Value =
        serde_json::from_str(W011_SSE_UTF8_OBSERVATIONS).expect("W011 observations");
    for case in observations["cases"].as_array().expect("cases") {
        let input = hex_bytes(case["input_hex"].as_str().expect("input hex"));
        let expected = &case["expected"];
        for mode in case["feed_modes"].as_array().expect("feed modes") {
            assert_sse_observation(&input, expected, mode.as_str().expect("feed mode string"));
        }
    }
}

#[test]
fn eof_flushes_incomplete_utf8_as_one_replacement_in_the_final_frame() {
    for prefix in [
        &[0xC3][..],
        &[0xE4][..],
        &[0xE4, 0xB8][..],
        &[0xF0][..],
        &[0xF0, 0x9F][..],
        &[0xF0, 0x9F, 0x8C][..],
    ] {
        let mut input = b"data: ".to_vec();
        input.extend_from_slice(prefix);
        let mut decoder = SseDecoder::default();
        assert!(decoder.feed(&input).unwrap().is_empty());
        let result = decoder.finish().unwrap();
        assert_eq!(result.invalid_utf8_replacements, 1);
        assert_eq!(result.frames.len(), 1);
        assert_eq!(result.frames[0].data, "�");
    }
}

#[test]
fn completed_split_utf8_scalars_are_emitted_once_without_replacements() {
    for scalar in ["é", "世", "🌍"] {
        let input = format!("data: {scalar}\n\n").into_bytes();
        let expected = SseDecoder::default()
            .feed(&input)
            .expect("whole scalar")
            .into_iter()
            .map(|frame| frame.data)
            .collect::<Vec<_>>();
        for split in 1..input.len() {
            let mut decoder = SseDecoder::default();
            let mut frames = decoder.feed(&input[..split]).unwrap();
            frames.extend(decoder.feed(&input[split..]).unwrap());
            frames.extend(decoder.finish().unwrap().frames);
            assert_eq!(
                frames.iter().map(|frame| &frame.data).collect::<Vec<_>>(),
                expected.iter().collect::<Vec<_>>()
            );
            assert_eq!(frames.len(), 1);
        }
    }
}

#[test]
fn invalid_utf8_replacements_preserve_sse_framing_and_count() {
    let cases = [
        (b"data: \xC3A\n\n".as_slice(), "�A", 1),
        (b"data: \xFF\n\n".as_slice(), "�", 1),
        (b": ignored \xE2".as_slice(), "", 1),
    ];
    for (input, expected_data, replacements) in cases {
        let mut decoder = SseDecoder::default();
        let frames = decoder.feed(input).unwrap();
        let result = decoder.finish().unwrap();
        let mut all_frames = frames;
        all_frames.extend(result.frames);
        assert_eq!(result.invalid_utf8_replacements, replacements);
        assert_eq!(all_frames.len(), 1);
        if expected_data.is_empty() {
            assert!(all_frames[0].is_comment_only);
        } else {
            assert_eq!(all_frames[0].data, expected_data);
        }
    }
}

#[test]
fn replacement_in_final_provider_data_is_a_typed_malformed_event() {
    for (input, fails_at_eof) in [
        (b"data: {\"choices\":[]}\xFF\n\n".as_slice(), false),
        (b"data: {\"choices\":[]}\xE2".as_slice(), true),
    ] {
        for one_byte in [false, true] {
            let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiChatSse);
            let mut push_error = None;
            if one_byte {
                for byte in input {
                    if let Err(error) = decoder.push(std::slice::from_ref(byte)) {
                        push_error = Some(error);
                        break;
                    }
                }
            } else {
                push_error = decoder.push(input).err();
            }
            if fails_at_eof {
                assert!(push_error.is_none());
                push_error = decoder.finish().err();
            }
            assert!(matches!(
                push_error,
                Some(eggpool::wire::StreamError::MalformedEvent(
                    eggpool::wire::CodecReasonCode::MalformedProviderEvent
                ))
            ));
        }
    }
}

#[test]
fn oversized_carry_is_a_typed_bounded_failure() {
    let mut decoder = SseDecoder::new(16);
    let error = decoder.feed(b"data: 01234567890123456789").unwrap_err();
    assert!(matches!(
        error,
        eggpool::wire::SseDecodeError::FrameTooLarge { limit: 16 }
    ));
}

#[test]
fn all_provider_streams_are_incremental_and_require_native_terminal_evidence() {
    let cases = [
        (
            StreamAdapterKind::OpenaiChatSse,
            TerminalEvidence::OpenaiDone,
        ),
        (
            StreamAdapterKind::OpenaiResponsesSse,
            TerminalEvidence::ResponsesCompleted,
        ),
        (
            StreamAdapterKind::AnthropicMessagesSse,
            TerminalEvidence::AnthropicMessageStop,
        ),
        (
            StreamAdapterKind::GeminiInteractionsSse,
            TerminalEvidence::GeminiCompleted,
        ),
        (
            StreamAdapterKind::GeminiGenerateContentSse,
            TerminalEvidence::GeminiCompleted,
        ),
    ];
    for (adapter, evidence) in cases {
        let bytes = fixture(adapter);
        let mut decoder = StreamEventDecoder::new(adapter);
        let mut events = Vec::new();
        for byte in &bytes {
            events.extend(decoder.push(std::slice::from_ref(byte)).unwrap());
        }
        let (final_events, summary) = decoder.finish().unwrap();
        events.extend(final_events);
        assert!(
            events
                .iter()
                .any(|event| event.event_type == CanonicalEventType::TextDelta)
        );
        if adapter == StreamAdapterKind::GeminiGenerateContentSse {
            let kinds: Vec<_> = events.iter().map(|event| event.event_type).collect();
            assert_eq!(
                kinds,
                vec![
                    CanonicalEventType::TextDelta,
                    CanonicalEventType::Usage,
                    CanonicalEventType::ResponseComplete
                ]
            );
        }
        assert_eq!(summary.outcome, StreamTerminalOutcome::Success);
        assert_eq!(summary.evidence, Some(evidence));
        assert!(summary.saw_terminal_event);
        assert_eq!(summary.bytes_observed, bytes.len());
        assert_eq!(summary.parser_error_count, 0);
    }
}

#[test]
fn eof_without_terminal_is_not_success_and_final_unterminated_event_is_flushed() {
    let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiChatSse);
    let events = decoder
        .push(b"data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}")
        .unwrap();
    assert!(events.is_empty());
    let (final_events, summary) = decoder.finish().unwrap();
    assert_eq!(final_events.len(), 1);
    assert_eq!(summary.outcome, StreamTerminalOutcome::EofAfterPartialBody);
    assert!(!summary.saw_terminal_event);
}

#[test]
fn malformed_event_is_typed_and_provider_error_is_not_dropped() {
    let mut malformed = StreamEventDecoder::new(StreamAdapterKind::OpenaiChatSse);
    let error = malformed.push(b"data: {not-json}\n\n").unwrap_err();
    assert!(matches!(
        error,
        eggpool::wire::StreamError::MalformedEvent(_)
    ));

    let mut provider_error = StreamEventDecoder::new(StreamAdapterKind::AnthropicMessagesSse);
    let events = provider_error
        .push(b"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded\",\"message\":\"retry\"}}\n\n")
        .unwrap();
    assert_eq!(events[0].event_type, CanonicalEventType::Error);
    let (_, summary) = provider_error.finish().unwrap();
    assert_eq!(summary.outcome, StreamTerminalOutcome::ProviderError);
    assert_eq!(summary.evidence, Some(TerminalEvidence::ProviderError));
}

#[test]
fn usage_preserves_explicit_zero_and_missing_fields() {
    let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
    decoder
        .push(b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":0,\"output_tokens\":0,\"total_tokens\":0,\"prompt_tokens_details\":{\"cached_tokens\":0}}}}\n\n")
        .unwrap();
    let (_, summary) = decoder.finish().unwrap();
    let usage = summary.usage.unwrap();
    assert_eq!(usage.input_tokens, Some(0));
    assert_eq!(usage.output_tokens, Some(0));
    assert_eq!(usage.cache_read_input_tokens, Some(0));
    assert_eq!(
        usage.cache_counter_status,
        eggpool::wire::ir::CacheCounterStatus::Reported
    );
    assert!(summary.saw_usage_completion);
}

#[test]
fn usage_normalization_distinguishes_omitted_unknown_and_zero() {
    assert!(normalize_usage(None, UsageProtocol::Openai).is_none());
    assert_eq!(
        normalize_usage(Some(&json!([])), UsageProtocol::Openai)
            .unwrap()
            .cache_counter_status,
        eggpool::wire::ir::CacheCounterStatus::UnknownFormat
    );
    let zero = normalize_usage(
        Some(&json!({
            "prompt_tokens": 0,
            "completion_tokens": 0,
            "total_tokens": 0,
            "prompt_tokens_details": {"cached_tokens": 0}
        })),
        UsageProtocol::Openai,
    )
    .unwrap();
    assert_eq!(zero.input_tokens, Some(0));
    assert_eq!(zero.cache_read_input_tokens, Some(0));
}

#[test]
fn cached_usage_normalizes_and_streams_project_without_zero_filling() {
    let examples = [
        (
            UsageProtocol::Openai,
            json!({
                "prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12,
                "prompt_tokens_details": {"cached_tokens": 3}
            }),
            10,
        ),
        (
            UsageProtocol::Anthropic,
            json!({"input_tokens": 7, "output_tokens": 2, "cache_read_input_tokens": 3}),
            7,
        ),
        (
            UsageProtocol::Gemini,
            json!({
                "promptTokenCount": 10, "candidatesTokenCount": 2,
                "totalTokenCount": 12, "cachedContentTokenCount": 3
            }),
            10,
        ),
    ];
    for (protocol, payload, reported_input) in examples {
        let usage = normalize_usage(Some(&payload), protocol).expect("usage exists");
        assert_eq!(usage.input_tokens, Some(7));
        assert_eq!(usage.input_tokens_reported, Some(reported_input));
        assert_eq!(usage.output_tokens, Some(2));
        assert_eq!(usage.cache_read_input_tokens, Some(3));
        assert_eq!(usage.accounting().prompt_tokens, Some(10));
        assert_eq!(usage.accounting().total_tokens, Some(12));
        assert_eq!(usage.accounting().quota_tokens, 12);
        assert_eq!(usage.accounting().cache_read_share_pct, Some(30.0));
        assert_eq!(
            usage.cache_counter_status,
            eggpool::wire::ir::CacheCounterStatus::Reported
        );
    }

    let usage = normalize_usage(
        Some(&json!({"prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12})),
        UsageProtocol::Openai,
    )
    .expect("provider usage exists");
    assert_eq!(usage.cache_read_input_tokens, None);
    assert_eq!(
        usage.cache_counter_status,
        eggpool::wire::ir::CacheCounterStatus::NotReported
    );
    assert_eq!(usage.accounting().prompt_tokens, Some(10));
    assert_eq!(usage.accounting().total_tokens, Some(12));
    let mut no_cache_event = event(CanonicalEventType::Usage);
    no_cache_event.usage = Some(usage);
    let encoded_no_cache = encode_client_event(ClientSurface::ChatCompletions, &no_cache_event)
        .expect("no-cache usage projects");
    let no_cache_text = String::from_utf8(encoded_no_cache).expect("no-cache event UTF-8");
    let no_cache_data = no_cache_text
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("Chat usage frame has data");
    let no_cache_payload: Value = serde_json::from_str(no_cache_data).unwrap();
    assert_eq!(no_cache_payload["usage"]["total_tokens"], 12);
    assert_eq!(
        normalize_usage(
            Some(&json!({"prompt_tokens": 2, "prompt_tokens_details": {"cached_tokens": 3}})),
            UsageProtocol::Openai,
        ),
        None,
        "stream normalization rejects impossible cached counts"
    );

    let mut usage_event = event(CanonicalEventType::Usage);
    usage_event.usage = Some(
        normalize_usage(
            Some(&json!({
                "prompt_tokens": 10, "completion_tokens": 2, "total_tokens": 12,
                "prompt_tokens_details": {"cached_tokens": 3}
            })),
            UsageProtocol::Openai,
        )
        .unwrap(),
    );
    let encoded_chat = encode_client_event(ClientSurface::ChatCompletions, &usage_event).unwrap();
    let chat_encoded = String::from_utf8(encoded_chat).unwrap();
    let chat_data = chat_encoded
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("Chat usage frame has data");
    let chat: Value = serde_json::from_str(chat_data).unwrap();
    assert_eq!(chat["usage"]["prompt_tokens"], 10);
    assert_eq!(chat["usage"]["prompt_tokens_details"]["cached_tokens"], 3);
    assert!(chat["usage"].get("cache_read_tokens").is_none());

    usage_event.usage.as_mut().unwrap().input_tokens = Some(7);
    let encoded_messages = encode_client_event(ClientSurface::Messages, &usage_event).unwrap();
    let messages_encoded = String::from_utf8(encoded_messages).unwrap();
    let messages_data = messages_encoded
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("Messages usage frame has data");
    let messages: Value = serde_json::from_str(messages_data).unwrap();
    assert_eq!(messages["usage"]["input_tokens"], 7);
    assert_eq!(messages["usage"]["cache_read_input_tokens"], 3);
}

#[test]
fn anthropic_stream_accepts_cache_read_larger_than_input_and_completes() {
    let source = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg-cache\",\"model\":\"m\",",
        "\"usage\":{\"input_tokens\":2,\"output_tokens\":1,\"cache_read_input_tokens\":3}}}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );
    let mut decoder = StreamEventDecoder::new(StreamAdapterKind::AnthropicMessagesSse);
    let mut events = decoder
        .push(source.as_bytes())
        .expect("Anthropic usage is additive");
    let (final_events, summary) = decoder.finish().expect("complete stream");
    events.extend(final_events);

    assert_eq!(summary.outcome, StreamTerminalOutcome::Success);
    assert_eq!(
        summary.evidence,
        Some(TerminalEvidence::AnthropicMessageStop)
    );
    assert!(events.iter().any(|event| event.usage.is_some()));
    let usage = summary.usage.expect("folded Anthropic usage");
    assert_eq!(usage.input_tokens, Some(2));
    assert_eq!(usage.input_tokens_reported, Some(2));
    assert_eq!(usage.cache_read_input_tokens, Some(3));
    assert_eq!(usage.output_tokens, Some(4));
    assert_eq!(usage.accounting().prompt_tokens, Some(5));
    assert_eq!(usage.total_tokens, Some(9));
}

#[test]
fn openai_stream_still_rejects_cache_read_larger_than_prompt() {
    let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiChatSse);
    let error = decoder
        .push(b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":2,\"completion_tokens\":1,\"prompt_tokens_details\":{\"cached_tokens\":3}}}\n\n")
        .unwrap_err();
    assert!(matches!(
        error,
        eggpool::wire::StreamError::MalformedEvent(_)
    ));
}

#[test]
fn client_event_encoding_preserves_surface_terminal_and_tool_grammar() {
    let mut text = eggpool::wire::ir::CanonicalEvent {
        event_type: CanonicalEventType::TextDelta,
        response_id: Some("r".into()),
        model: Some("m".into()),
        index: Some(0),
        delta: Some("hi".into()),
        call_id: None,
        name: None,
        arguments: None,
        finish_reason: None,
        usage: None,
        error_type: None,
        error_message: None,
    };
    assert!(
        String::from_utf8(encode_client_event(ClientSurface::ChatCompletions, &text).unwrap())
            .unwrap()
            .contains("hi")
    );
    text.event_type = CanonicalEventType::ResponseComplete;
    assert_eq!(
        encode_client_event(ClientSurface::ChatCompletions, &text).unwrap(),
        b"data: [DONE]\n\n"
    );
    text.event_type = CanonicalEventType::ToolCallArgumentsDelta;
    text.call_id = Some("call-1".into());
    text.delta = Some("{\"q\":1}".into());
    let anthropic =
        String::from_utf8(encode_client_event(ClientSurface::Messages, &text).unwrap()).unwrap();
    assert!(anthropic.contains("input_json_delta"));
    assert!(!anthropic.contains("call-1"));
}

#[test]
fn finite_codec_trait_exposes_stream_decode_and_encode() {
    let codec = eggpool::wire::OpenAiChatCodec;
    let decoded = codec
        .decode_stream_event(&json!({"data":"[DONE]"}))
        .unwrap();
    assert_eq!(
        decoded.value[0].event_type,
        CanonicalEventType::ResponseComplete
    );
    let event = decoded.value[0].clone();
    assert_eq!(
        codec
            .encode_stream_event(&event, ClientSurface::ChatCompletions)
            .unwrap(),
        b"data: [DONE]\n\n"
    );
}

fn event(event_type: CanonicalEventType) -> eggpool::wire::ir::CanonicalEvent {
    eggpool::wire::ir::CanonicalEvent {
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

#[test]
fn translated_responses_stream_has_authoritative_completed_items() {
    let mut encoder = ClientStreamEncoder::new(ClientSurface::Responses);
    let mut bytes = Vec::new();
    let mut text = event(CanonicalEventType::TextDelta);
    text.delta = Some("hello".into());
    bytes.extend(encoder.encode(&text).unwrap());

    let mut start = event(CanonicalEventType::ToolCallStart);
    start.call_id = Some("call_1".into());
    start.name = Some("lookup".into());
    bytes.extend(encoder.encode(&start).unwrap());
    let mut args = event(CanonicalEventType::ToolCallArgumentsDelta);
    args.call_id = Some("call_1".into());
    args.delta = Some(r#"{"q":"rust"}"#.into());
    bytes.extend(encoder.encode(&args).unwrap());
    let mut stop = event(CanonicalEventType::ToolCallStop);
    stop.call_id = Some("call_1".into());
    bytes.extend(encoder.encode(&stop).unwrap());
    bytes.extend(
        encoder
            .encode(&event(CanonicalEventType::ResponseComplete))
            .unwrap(),
    );

    let mut decoder = SseDecoder::default();
    let frames = decoder.feed(&bytes).unwrap();
    let mut frames = frames;
    frames.extend(decoder.finish().unwrap().frames);
    let payloads: Vec<Value> = frames
        .iter()
        .filter_map(|frame| serde_json::from_str(&frame.data).ok())
        .collect();
    let done_items: Vec<&Value> = payloads
        .iter()
        .filter(|payload| payload["type"] == "response.output_item.done")
        .collect();
    assert_eq!(
        done_items.len(),
        2,
        "assistant and function items must close"
    );
    let function = done_items
        .iter()
        .find(|payload| payload["item"]["type"] == "function_call")
        .expect("function item completion");
    assert_eq!(function["item"]["call_id"], "call_1");
    assert_eq!(function["item"]["name"], "lookup");
    assert_eq!(function["item"]["arguments"], r#"{"q":"rust"}"#);
    assert_eq!(function["item"]["status"], "completed");
    assert_ne!(function["item"]["id"], "call_1");
    let terminal = payloads
        .iter()
        .find(|payload| payload["type"] == "response.completed")
        .expect("Responses terminal");
    assert!(
        terminal["response"]["id"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
    );
    let sequence_numbers: Vec<u64> = payloads
        .iter()
        .filter_map(|payload| payload["sequence_number"].as_u64())
        .collect();
    assert!(sequence_numbers.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn responses_decoder_maps_item_id_to_call_id_and_deduplicates_completion() {
    let source = concat!(
        "event: response.output_item.added\n",
        "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_item\",\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"lookup\"}}\n\n",
        "event: response.function_call_arguments.delta\n",
        "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_item\",\"delta\":\"{}\"}\n\n",
        "event: response.output_item.done\n",
        "data: {\"type\":\"response.output_item.done\",\"item\":{\"id\":\"fc_item\",\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"lookup\",\"arguments\":\"{}\",\"status\":\"completed\"}}\n\n",
        "event: response.output_item.done\n",
        "data: {\"type\":\"response.output_item.done\",\"item\":{\"id\":\"fc_item\",\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"lookup\",\"arguments\":\"{}\",\"status\":\"completed\"}}\n\n",
    );
    let mut decoder = StreamEventDecoder::new(StreamAdapterKind::OpenaiResponsesSse);
    let events = decoder.push(source.as_bytes()).unwrap();
    let starts: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == CanonicalEventType::ToolCallStart)
        .collect();
    let deltas: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == CanonicalEventType::ToolCallArgumentsDelta)
        .collect();
    let stops: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == CanonicalEventType::ToolCallStop)
        .collect();
    assert_eq!(starts.len(), 1);
    assert_eq!(deltas.len(), 1);
    assert_eq!(starts[0].call_id.as_deref(), Some("call_1"));
    assert_eq!(deltas[0].call_id.as_deref(), Some("call_1"));
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].call_id.as_deref(), Some("call_1"));
    assert_eq!(stops[0].arguments.as_deref(), Some("{}"));
}

#[test]
fn translated_responses_encoder_rejects_unbounded_active_text() {
    let mut encoder = ClientStreamEncoder::new(ClientSurface::Responses);
    let mut text = event(CanonicalEventType::TextDelta);
    text.delta = Some("x".repeat(256 * 1024 + 1));
    assert!(matches!(
        encoder.encode(&text),
        Err(eggpool::wire::CodecError {
            reason: eggpool::wire::CodecReasonCode::ResourceLimitViolation,
            ..
        })
    ));
}

#[test]
fn canonical_tool_events_from_each_provider_family_close_as_responses_items() {
    let fixtures = [
        (
            StreamAdapterKind::OpenaiChatSse,
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"chat_call\",\"function\":{\"name\":\"lookup\",\"arguments\":\"{\\\"q\\\":\\\"x\\\"}\"}}]}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n"
            ),
        ),
        (
            StreamAdapterKind::AnthropicMessagesSse,
            concat!(
                "event: content_block_start\n",
                "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"anthropic_call\",\"name\":\"lookup\"}}\n\n",
                "event: content_block_delta\n",
                "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{}\"}}\n\n",
                "event: content_block_stop\n",
                "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: message_stop\n",
                "data: {\"type\":\"message_stop\"}\n\n"
            ),
        ),
        (
            StreamAdapterKind::GeminiInteractionsSse,
            concat!(
                "event: step.start\n",
                "data: {\"event_type\":\"step.start\",\"index\":0,\"step\":{\"type\":\"function_call\",\"id\":\"gemini_call\",\"name\":\"lookup\"}}\n\n",
                "event: step.delta\n",
                "data: {\"event_type\":\"step.delta\",\"index\":0,\"delta\":{\"type\":\"arguments_delta\",\"arguments\":\"{}\"}}\n\n",
                "event: interaction.completed\n",
                "data: {\"event_type\":\"interaction.completed\",\"interaction\":{\"status\":\"completed\"}}\n\n"
            ),
        ),
    ];
    for (adapter, source) in fixtures {
        let mut decoder = StreamEventDecoder::new(adapter);
        let mut events = decoder.push(source.as_bytes()).unwrap();
        events.extend(decoder.finish().unwrap().0);
        let mut encoder = ClientStreamEncoder::new(ClientSurface::Responses);
        let mut encoded = Vec::new();
        for event in events {
            encoded.extend(encoder.encode(&event).unwrap());
        }
        let mut framing = SseDecoder::default();
        let mut frames = framing.feed(&encoded).unwrap();
        frames.extend(framing.finish().unwrap().frames);
        assert!(frames.iter().any(|frame| {
            frame.event.as_deref() == Some("response.output_item.done")
                && frame.data.contains("function_call")
                && frame.data.contains("\"status\":\"completed\"")
        }));
        assert!(
            frames
                .iter()
                .any(|frame| frame.event.as_deref() == Some("response.completed"))
        );
    }
}
