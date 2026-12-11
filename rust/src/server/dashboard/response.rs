use super::*;

pub(super) fn static_response(body: &[u8], content_type: &str, cache_control: &str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, cache_control),
        ],
        body.to_vec(),
    )
        .into_response()
}

pub(in crate::server) fn json_response(status: StatusCode, value: Value) -> Response {
    (status, axum::Json(value)).into_response()
}

pub(in crate::server) fn degraded(reason: &str) -> Response {
    json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({"status": "degraded", "reason": reason}),
    )
}

pub(in crate::server) fn apply_html_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    // The referrer stays inside this instance.
    //
    // `no-referrer` would strip the browser's own provenance as well: a
    // Chromium page served with that policy makes its same-origin form post
    // carry `Origin: null`, because the browser derives the `Origin` header
    // from the referrer policy. The origin check then refuses a sign-in or a
    // console mutation that was never cross-origin. `same-origin` withholds
    // the referrer from every other origin, which is the leak this header
    // exists to prevent, and leaves the browser's own provenance intact.
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static("frame-ancestors 'none'; base-uri 'none'; form-action 'self'"),
    );
}

pub(in crate::server) fn html_response(body: String) -> Response {
    let mut response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        body,
    )
        .into_response();
    apply_html_security_headers(&mut response);
    response
}

/// The content security policy for a public page.
///
/// The public surface is server-rendered: it carries an inline stylesheet,
/// the operator's own images, and nothing else. The default source is none,
/// so a browser refuses to run a script, load a frame, or reach any other
/// origin, even if a script were introduced by mistake.
pub(in crate::server) const PUBLIC_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// Apply the public page security headers.
///
/// The console keeps its own policy, because the console loads its own
/// stylesheet and its own script.
pub(in crate::server) fn apply_public_html_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    // The referrer stays inside this instance, for the reason the console
    // policy gives: `no-referrer` would strip the browser's own `Origin`
    // header and make a same-origin post look cross-origin.
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(PUBLIC_CSP),
    );
}

/// The response of a public page.
///
/// Public HTML is served under the public policy rather than the console
/// policy, so "this page runs no script" is enforced by the browser and not
/// only by convention.
pub(in crate::server) fn public_html_response(body: String) -> Response {
    let mut response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        body,
    )
        .into_response();
    apply_public_html_security_headers(&mut response);
    response
}

#[cfg(test)]
mod tests {
    use super::{
        PUBLIC_CSP, apply_public_html_security_headers, html_response, json_response,
        public_html_response, static_response,
    };
    use axum::http::{StatusCode, header};
    use serde_json::json;

    #[test]
    fn html_security_headers_apply_only_to_html_responses() {
        let html = html_response("<p>dashboard</p>".to_owned());
        let headers = html.headers();
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(headers.get("referrer-policy").unwrap(), "same-origin");
        assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
        assert_eq!(
            headers.get("content-security-policy").unwrap(),
            "frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
        );
        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );

        let json = json_response(StatusCode::OK, json!({"ok": true}));
        let static_asset = static_response(b"asset", "text/css", "public, max-age=60");
        for response in [json, static_asset] {
            for name in [
                "x-content-type-options",
                "referrer-policy",
                "x-frame-options",
                "content-security-policy",
            ] {
                assert!(response.headers().get(name).is_none(), "unexpected {name}");
            }
        }
    }

    #[test]
    fn the_public_policy_forbids_script_by_default() {
        // The public surface is server-rendered, so its policy refuses every
        // source by default and names only the inline stylesheet and the
        // instance's own images.
        assert!(PUBLIC_CSP.contains("default-src 'none'"));
        assert!(PUBLIC_CSP.contains("style-src 'unsafe-inline'"));
        assert!(PUBLIC_CSP.contains("img-src 'self'"));
        assert!(PUBLIC_CSP.contains("form-action 'self'"));
        assert!(!PUBLIC_CSP.contains("script-src"), "{PUBLIC_CSP}");

        let public = public_html_response("<p>public</p>".to_owned());
        let headers = public.headers();
        assert_eq!(headers.get("content-security-policy").unwrap(), PUBLIC_CSP);
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(headers.get("referrer-policy").unwrap(), "same-origin");
        assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");

        // The console keeps its own policy, because the console loads its own
        // stylesheet and its own script.
        let console = html_response("<p>console</p>".to_owned());
        assert_ne!(
            console.headers().get("content-security-policy").unwrap(),
            PUBLIC_CSP
        );
        assert!(
            !console
                .headers()
                .get("content-security-policy")
                .unwrap()
                .to_str()
                .unwrap()
                .contains("default-src")
        );
    }

    #[test]
    fn the_public_headers_are_applied_without_touching_the_body() {
        let mut response = html_response("<p>public</p>".to_owned());
        apply_public_html_security_headers(&mut response);
        assert_eq!(
            response.headers().get("content-security-policy").unwrap(),
            PUBLIC_CSP
        );
    }
}
