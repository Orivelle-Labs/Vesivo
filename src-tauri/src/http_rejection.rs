//! Closed, optional rejection metadata. Provider text never enters NativeError.
use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderMap};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MAX_BODY: usize = 8192;
const MAX_CODE: usize = 64;
const MAX_PARAMETER: usize = 96;
const HEADER: &str = "x-orivelle-error-code";

macro_rules! error_codes {
    ($($variant:ident => $wire:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum ErrorCode { Unknown, $($variant),+ }
        impl ErrorCode {
            fn known(value: &str) -> Option<Self> {
                match value { $($wire => Some(Self::$variant),)+ _ => None }
            }
        }
        #[cfg(test)]
        const KNOWN_CODES: &[(&str, ErrorCode)] = &[$(($wire, ErrorCode::$variant)),+];
    };
}
error_codes! {
    InvalidRequest => "invalid_request",
    InvalidRequestError => "invalid_request_error",
    InvalidJson => "invalid_json",
    UnsupportedParameter => "unsupported_parameter",
    InvalidStream => "invalid_stream",
    InvalidPromptCacheContext => "invalid_prompt_cache_context",
    PreviousResponseIdUnsupported => "previous_response_id_unsupported",
    ContextLengthExceeded => "context_length_exceeded",
    UnprocessableEntity => "unprocessable_entity",
    ModelRequired => "model_required",
    ModelUnavailable => "model_unavailable",
    UpstreamModelNotAuthorized => "upstream_model_not_authorized",
    ExecutionPreflightDenied => "execution_preflight_denied",
    ExecutionPreflightBindingChanged => "execution_preflight_binding_changed",
    ExecutionAlreadyFinished => "execution_already_finished",
    ExecutionRequestConflict => "execution_request_conflict",
    SubaccountGenerationAdmissionConflict => "subaccount_generation_admission_conflict",
    SubaccountGenerationAdmissionExpired => "subaccount_generation_admission_expired",
    ReasoningInvalidShape => "reasoning_invalid_shape",
    ReasoningDuplicateControl => "reasoning_duplicate_control",
    ReasoningUpdateOrderInvalid => "reasoning_update_order_invalid",
    ReasoningUpdateInvalid => "reasoning_update_invalid",
    ReasoningControlsTooLarge => "reasoning_controls_too_large",
    ReasoningInvalidOperation => "reasoning_invalid_operation",
    ReasoningEffortDenied => "reasoning_effort_denied",
    ReasoningEffortRequired => "reasoning_effort_required",
    ReasoningEffortUnsupported => "reasoning_effort_unsupported",
    ReasoningCapabilityUnknown => "reasoning_capability_unknown",
    ReasoningFinalControlMismatch => "reasoning_final_control_mismatch",
    ReasoningInheritanceUnknown => "reasoning_inheritance_unknown",
    ServiceTierInvalidShape => "service_tier_invalid_shape",
    FastModeUnsupported => "fast_mode_unsupported",
    FastPolicyUnavailable => "fast_policy_unavailable",
    InvalidApiKey => "invalid_api_key",
    CodexClientVersionTooOld => "codex_client_version_too_old",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Parameter {
    Unknown,
    Model,
    Messages,
    ToolsSchema,
    ToolChoice,
    ParallelToolCalls,
    MaxTokens,
    Stream,
}
impl Parameter {
    fn known(value: Option<&str>) -> Self {
        let Some(value) = value.filter(|s| s.len() <= MAX_PARAMETER) else {
            return Self::Unknown;
        };
        match value {
            "model" => Self::Model,
            "messages" => Self::Messages,
            "tools" => Self::ToolsSchema,
            "tool_choice" => Self::ToolChoice,
            "parallel_tool_calls" => Self::ParallelToolCalls,
            "max_tokens" => Self::MaxTokens,
            "stream" => Self::Stream,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HttpDiagnostic {
    pub(crate) http_status: u16,
    pub(crate) error_code: ErrorCode,
    pub(crate) parameter: Parameter,
}
impl HttpDiagnostic {
    pub(crate) fn unknown(http_status: u16) -> Self {
        Self {
            http_status,
            error_code: ErrorCode::Unknown,
            parameter: Parameter::Unknown,
        }
    }
}

#[derive(Clone, Copy)]
enum CodeSource {
    Missing,
    Known(ErrorCode),
    Invalid,
}
fn code(value: Option<&str>) -> CodeSource {
    match value {
        None => CodeSource::Missing,
        Some(value) if value.len() <= MAX_CODE => ErrorCode::known(value)
            .map(CodeSource::Known)
            .unwrap_or(CodeSource::Invalid),
        Some(_) => CodeSource::Invalid,
    }
}
fn header_code(headers: &HeaderMap) -> CodeSource {
    let mut values = headers.get_all(HEADER).iter();
    let Some(value) = values.next() else {
        return CodeSource::Missing;
    };
    if values.next().is_some() || value.as_bytes().len() > MAX_CODE {
        return CodeSource::Invalid;
    }
    value
        .to_str()
        .map(|value| code(Some(value)))
        .unwrap_or(CodeSource::Invalid)
}
fn combined(a: CodeSource, b: CodeSource) -> ErrorCode {
    match (a, b) {
        (CodeSource::Known(a), CodeSource::Known(b)) if a == b => a,
        (CodeSource::Known(value), CodeSource::Missing)
        | (CodeSource::Missing, CodeSource::Known(value)) => value,
        _ => ErrorCode::Unknown,
    }
}

// Borrow only the two fields of interest; ignored message/id/raw fields are not
// allocated or copied. Duplicate known fields and non-string values are invalid.
#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    error: ErrorFields<'a>,
}
#[derive(Deserialize)]
struct ErrorFields<'a> {
    #[serde(default, borrow)]
    code: Option<&'a str>,
    #[serde(default, borrow)]
    param: Option<&'a str>,
}
fn classify(status: u16, headers: &HeaderMap, body: &[u8]) -> HttpDiagnostic {
    let unknown = HttpDiagnostic::unknown(status);
    if body.len() > MAX_BODY
        || headers
            .get_all(HEADER)
            .iter()
            .any(|value| value.as_bytes().len() > MAX_CODE)
    {
        return unknown;
    }
    let header = header_code(headers);
    if body.is_empty() {
        return HttpDiagnostic {
            error_code: combined(header, CodeSource::Missing),
            ..unknown
        };
    }
    let json_type = headers
        .get(CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| {
            s.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
        });
    if !json_type {
        return unknown;
    }
    let Ok(envelope) = serde_json::from_slice::<Envelope<'_>>(body) else {
        return unknown;
    };
    if envelope.error.code.is_some_and(|s| s.len() > MAX_CODE)
        || envelope
            .error
            .param
            .is_some_and(|s| s.len() > MAX_PARAMETER)
    {
        return unknown;
    }
    HttpDiagnostic {
        http_status: status,
        error_code: combined(header, code(envelope.error.code)),
        parameter: Parameter::known(envelope.error.param),
    }
}

pub(crate) async fn read(response: &mut reqwest::Response, deadline: Instant) -> HttpDiagnostic {
    let status = response.status().as_u16();
    let unknown = HttpDiagnostic::unknown(status);
    if Instant::now() >= deadline
        || response.headers().get(CONTENT_LENGTH).is_some_and(|v| {
            v.to_str()
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .is_none_or(|n| n > MAX_BODY as u64)
        })
    {
        return unknown;
    }
    let read_deadline = deadline.min(Instant::now() + Duration::from_secs(1));
    let collecting = async {
        let mut body = Zeroizing::new(Vec::new());
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) if body.len() + chunk.len() <= MAX_BODY => {
                    body.extend_from_slice(&chunk);
                }
                Ok(None) => return classify(status, response.headers(), &body),
                _ => return unknown,
            }
        }
    };
    tokio::time::timeout_at(tokio::time::Instant::from_std(read_deadline), collecting)
        .await
        .unwrap_or(unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    const CANARY: &str = "CANARY-secret-path-token-account-request-id";
    fn json_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers
    }
    fn body(code: Option<&str>, param: Option<&str>) -> Vec<u8> {
        serde_json::to_vec(&json!({"error":{"code":code,"param":param,"message":CANARY,"request_id":CANARY},"raw":CANARY})).unwrap()
    }
    #[test]
    fn http_rejection_vocabulary_conflicts_and_private_serialization_are_closed() {
        assert_eq!(KNOWN_CODES.len(), 35);
        let headers = json_headers();
        for (wire, expected) in KNOWN_CODES {
            let diagnostic = classify(422, &headers, &body(Some(wire), Some("tools")));
            assert_eq!(diagnostic.error_code, *expected);
            assert_eq!(diagnostic.parameter, Parameter::ToolsSchema);
            assert_eq!(serde_json::to_value(expected).unwrap(), *wire);
            assert!(!serde_json::to_string(&diagnostic).unwrap().contains(CANARY));
        }
        for (raw, expected) in [
            ("model", Parameter::Model),
            ("messages", Parameter::Messages),
            ("tools", Parameter::ToolsSchema),
            ("tool_choice", Parameter::ToolChoice),
            ("parallel_tool_calls", Parameter::ParallelToolCalls),
            ("max_tokens", Parameter::MaxTokens),
            ("stream", Parameter::Stream),
            ("tools[0].function.parameters", Parameter::Unknown),
            (CANARY, Parameter::Unknown),
        ] {
            assert_eq!(
                classify(422, &headers, &body(Some("invalid_request"), Some(raw))).parameter,
                expected
            );
        }
        for raw in [CANARY.to_owned(), "invalid_request ".into()] {
            assert_eq!(
                classify(422, &headers, &body(Some(&raw), Some("tools"))).error_code,
                ErrorCode::Unknown
            );
        }
        assert_eq!(
            classify(422, &headers, &body(Some(&"x".repeat(65)), Some("tools"))),
            HttpDiagnostic::unknown(422)
        );
        assert_eq!(
            classify(
                422,
                &headers,
                &body(Some("invalid_request"), Some(&"x".repeat(97)))
            ),
            HttpDiagnostic::unknown(422)
        );
        let mut long_header = headers.clone();
        long_header.insert(HEADER, HeaderValue::from_str(&"x".repeat(65)).unwrap());
        assert_eq!(
            classify(
                422,
                &long_header,
                &body(Some("invalid_request"), Some("tools"))
            ),
            HttpDiagnostic::unknown(422)
        );
        for (header, expected) in [
            ("invalid_request", ErrorCode::InvalidRequest),
            ("invalid_api_key", ErrorCode::Unknown),
            (CANARY, ErrorCode::Unknown),
        ] {
            let mut h = json_headers();
            h.insert(HEADER, HeaderValue::from_str(header).unwrap());
            assert_eq!(
                classify(422, &h, &body(Some("invalid_request"), Some("tools"))).error_code,
                expected
            );
        }
        let mut h = json_headers();
        h.insert(HEADER, HeaderValue::from_static("model_required"));
        assert_eq!(
            classify(422, &h, &body(None, None)).error_code,
            ErrorCode::ModelRequired
        );
        assert_eq!(classify(422, &h, b"").error_code, ErrorCode::ModelRequired);
        h.append(HEADER, HeaderValue::from_static("model_required"));
        assert_eq!(
            classify(422, &h, &body(Some("model_required"), None)).error_code,
            ErrorCode::Unknown
        );
        for raw in [
            br#"{"error":{"code":"invalid_request","code":"model_required"}}"#.as_slice(),
            br#"{"error":{"param":"tools","param":"model"}}"#,
            br#"{"error":{},"error":{}}"#,
            br#"{"error":{"code":7,"param":"tools"}}"#,
            br#"{"error":{"param":{},"message":"CANARY"}}"#,
            br#"{"error":null}"#,
            b"{",
            b"[]",
        ] {
            assert_eq!(classify(422, &headers, raw), HttpDiagnostic::unknown(422));
        }
        assert_eq!(
            classify(422, &headers, &vec![b'x'; MAX_BODY + 1]),
            HttpDiagnostic::unknown(422)
        );
        let mut html = headers.clone();
        html.insert(CONTENT_TYPE, HeaderValue::from_static("text/html"));
        assert_eq!(
            classify(422, &html, &body(Some("invalid_request"), None)),
            HttpDiagnostic::unknown(422)
        );
        let error = crate::protocol::NativeError::new(
            "unsupported",
            "模型服务返回 HTTP 422，本轮请求未完成。",
        );
        assert_eq!(error.private_model_error().as_object().unwrap().len(), 2);
        let detailed = error.with_http_diagnostic(classify(
            422,
            &headers,
            &body(Some("invalid_request"), Some("tools")),
        ));
        let private = detailed.private_model_error();
        assert_eq!(
            private["httpDiagnostic"],
            json!({"httpStatus":422,"errorCode":"invalid_request","parameter":"tools_schema"})
        );
        assert_eq!(private["httpDiagnostic"].as_object().unwrap().len(), 3);
        assert!(!private.to_string().contains(CANARY));
        assert_eq!(
            crate::protocol::error_reply("synthetic", 1, detailed)["error"]
                .as_object()
                .unwrap()
                .len(),
            2
        );
    }

    fn server(
        headers: &str,
        body: Vec<u8>,
        declared: usize,
        delay: Duration,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/rejection", listener.local_addr().unwrap());
        let headers = headers.to_owned();
        let job = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 4096];
            while !request.windows(4).any(|s| s == b"\r\n\r\n") {
                let n = stream.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..n]);
            }
            let _ = write!(
                stream,
                "HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: {declared}\r\nConnection: close\r\n{headers}\r\n"
            );
            let _ = stream.flush();
            std::thread::sleep(delay);
            let _ = stream.write_all(&body);
        });
        (url, job)
    }
    #[tokio::test]
    async fn http_rejection_body_collection_is_bounded_and_never_loses_received_status() {
        for variant in [
            "known",
            "empty_header",
            "oversize",
            "read_error",
            "timeout",
            "wait_cap",
            "nonjson",
        ] {
            let mut bytes = body(Some("unsupported_parameter"), Some("max_tokens"));
            let mut headers = "Content-Type: application/json\r\n";
            let mut delay = Duration::ZERO;
            if variant == "empty_header" {
                bytes.clear();
                headers = "X-Orivelle-Error-Code: model_required\r\n";
            }
            if variant == "oversize" {
                bytes = vec![b'x'; MAX_BODY + 1];
            }
            if variant == "timeout" {
                delay = Duration::from_millis(250);
            }
            if variant == "wait_cap" {
                delay = Duration::from_millis(1500);
            }
            if variant == "nonjson" {
                headers = "Content-Type: text/html\r\n";
            }
            let declared = bytes.len() + if variant == "read_error" { 1 } else { 0 };
            let (url, job) = server(headers, bytes, declared, delay);
            let client = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap();
            let mut response = client.get(url).send().await.unwrap();
            let started = Instant::now();
            let budget = if variant == "wait_cap" { 2500 } else { 100 };
            let result = read(&mut response, started + Duration::from_millis(budget)).await;
            assert_eq!(result.http_status, 422);
            if variant == "known" {
                assert_eq!(result.error_code, ErrorCode::UnsupportedParameter);
                assert_eq!(result.parameter, Parameter::MaxTokens);
            } else if variant == "empty_header" {
                assert_eq!(result.error_code, ErrorCode::ModelRequired);
                assert_eq!(result.parameter, Parameter::Unknown);
            } else {
                assert_eq!(result, HttpDiagnostic::unknown(422));
            }
            if variant == "wait_cap" {
                assert!(started.elapsed() >= Duration::from_millis(900));
                assert!(started.elapsed() < Duration::from_millis(1400));
            } else {
                assert!(started.elapsed() < Duration::from_millis(500));
            }
            assert!(!serde_json::to_string(&result).unwrap().contains(CANARY));
            job.join().unwrap();
        }
    }
}
