use eggpool_wire::{
    adaptation::LossPolicy,
    ir::ClientSurface,
    profile::{WireRegistryError, WireSurface},
};

#[test]
fn loss_policy_string_parsers_agree() {
    for (input, expected) in [("warn", LossPolicy::Warn), ("reject", LossPolicy::Reject)] {
        assert_eq!(input.parse::<LossPolicy>(), Ok(expected));
        assert_eq!(LossPolicy::try_from(input), Ok(expected));
        assert_eq!(serde_json::to_value(expected).unwrap(), input);
    }
    for input in ["", "Warn", "reject ", "unknown"] {
        let expected = Err("loss policy must be warn or reject");
        assert_eq!(input.parse::<LossPolicy>(), expected);
        assert_eq!(LossPolicy::try_from(input), expected);
    }
}

#[test]
fn client_surface_string_parsers_agree() {
    for expected in [
        ClientSurface::ChatCompletions,
        ClientSurface::Responses,
        ClientSurface::Messages,
    ] {
        let input = expected.as_str();
        assert_eq!(input.parse::<ClientSurface>(), Ok(expected));
        assert_eq!(ClientSurface::try_from(input), Ok(expected));
    }
    for input in ["", "Responses", "messages ", "unknown"] {
        let expected = Err("unsupported client surface");
        assert_eq!(input.parse::<ClientSurface>(), expected);
        assert_eq!(ClientSurface::try_from(input), expected);
    }
}

#[test]
fn wire_surface_string_parsers_agree() {
    for expected in WireSurface::ALL {
        let input = expected.as_str();
        assert_eq!(input.parse::<WireSurface>(), Ok(expected));
        assert_eq!(WireSurface::try_from(input), Ok(expected));
        assert_eq!(serde_json::to_value(expected).unwrap(), input);
    }
    for input in ["", "OpenaiResponses", "openai_responses ", "unknown"] {
        assert_eq!(
            input.parse::<WireSurface>(),
            Err(WireRegistryError::UnknownProfile(input.to_owned()))
        );
        assert_eq!(
            WireSurface::try_from(input),
            Err(WireRegistryError::UnknownProfile(input.to_owned()))
        );
    }
}
