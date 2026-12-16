//! Vision-model analysis of a capture ("what is this screenshot, what next?").
//!
//! Talks to any **OpenAI-compatible** `/chat/completions` endpoint: OpenAI,
//! OpenRouter, DashScope / Zhipu / Moonshot, or a local Ollama / LM Studio
//! server — the request shape is the one every one of them implements. There is
//! no SDK dependency and no streaming: one POST, one answer, run on a worker
//! thread so the GUI never blocks.
//!
//! Error strings are `TAG: detail` like `translate.rs`; the UI localises the
//! tag and keeps the detail for diagnostics.

use image::RgbaImage;

pub const ERR_CONFIG: &str = "config";
pub const ERR_KEY: &str = "key";
pub const ERR_URL: &str = "url";
pub const ERR_NETWORK: &str = "network";
pub const ERR_RESPONSE: &str = "response";
pub const ERR_IMAGE: &str = "image";

fn err(tag: &str, detail: impl std::fmt::Display) -> String {
    format!("{tag}: {detail}")
}

/// Everything one analysis needs — assembled by the caller from `AiPrefs` so
/// this module stays free of config/UI types and is unit-testable in isolation.
#[derive(Debug, Clone)]
pub struct AiRequest<'a> {
    /// Base URL as the user typed it, e.g. `https://api.openai.com/v1`.
    pub base_url: &'a str,
    /// Bearer token. May be empty for local servers.
    pub api_key: &'a str,
    /// Model id, e.g. `gpt-4o-mini`.
    pub model: &'a str,
    /// Instruction / question about the image.
    pub prompt: &'a str,
    pub max_tokens: u32,
    pub timeout_secs: u32,
    /// Longest side the image is scaled down to before it is sent.
    pub max_side: u32,
    /// Locally recognised text, appended as context when available.
    pub ocr_text: Option<&'a str>,
    /// Resolved proxy URL (`None` = direct).
    pub proxy: Option<&'a str>,
}

/// Whether an endpoint is a loopback server, which is what lets Ollama /
/// LM Studio work without an API key.
fn is_local_endpoint(base_url: &str) -> bool {
    let lower = base_url.trim().to_ascii_lowercase();
    // authority = everything after "scheme://" up to the first '/'
    let authority = lower
        .split("://")
        .nth(1)
        .unwrap_or(&lower)
        .split('/')
        .next()
        .unwrap_or("");
    // strip userinfo ("user:pass@host")
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    // host = authority without a trailing ":port". IPv6 literals are bracketed
    // (`[::1]:8080`) and contain colons themselves, so handle that first.
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "::1" | "::")
}

/// Whether these settings can actually run: a model, a URL, and a key unless
/// the endpoint is local.
pub fn is_usable(base_url: &str, api_key: &str, model: &str) -> bool {
    if !base_url.trim().starts_with("http") || model.trim().is_empty() {
        return false;
    }
    !api_key.trim().is_empty() || is_local_endpoint(base_url)
}

/// The `/chat/completions` URL for a base URL. Accepts a base (`…/v1`), a full
/// endpoint (`…/v1/chat/completions`) or an Ollama-style root.
pub fn chat_endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    }
}

/// Longest-side bound for the image that is sent to the model: a 4K capture
/// base64-encoded is ~8 MB and most endpoints reject it outright, while the
/// task (describe / suggest next steps) gains nothing from the extra pixels.
pub fn fit_within(w: u32, h: u32, max_side: u32) -> (u32, u32) {
    let max_side = max_side.max(64);
    let longest = w.max(h);
    if longest == 0 {
        return (1, 1);
    }
    if longest <= max_side {
        return (w.max(1), h.max(1));
    }
    let scale = max_side as f32 / longest as f32;
    (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    )
}

/// Encode the image for the request: scaled down to `max_side`, PNG when that
/// stays small, JPEG when the PNG would be too large to post comfortably.
fn prepare_image(image: &RgbaImage, max_side: u32) -> Result<Vec<u8>, String> {
    let (w, h) = fit_within(image.width(), image.height(), max_side);
    let scaled = if (w, h) == (image.width(), image.height()) {
        image.clone()
    } else {
        image::imageops::resize(image, w, h, image::imageops::FilterType::Lanczos3)
    };
    let mut png = std::io::Cursor::new(Vec::new());
    scaled
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| err(ERR_IMAGE, e))?;
    let bytes = png.into_inner();
    // 3 MiB of base64 is ~4 MiB of request body; above that, JPEG buys a big
    // cut in size for the kind of lossy content screenshots usually are.
    if bytes.len() <= 3 * 1024 * 1024 {
        return Ok(bytes);
    }
    let mut jpg = std::io::Cursor::new(Vec::new());
    let rgb = image::DynamicImage::ImageRgba8(scaled).to_rgb8();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 88);
    enc.encode_image(&rgb).map_err(|e| err(ERR_IMAGE, e))?;
    Ok(jpg.into_inner())
}

/// The JSON body for `/chat/completions`: one system instruction plus one user
/// message carrying the instruction text, the local OCR text (when enabled) and
/// the image as a `data:` URL.
pub fn build_body(
    model: &str,
    prompt: &str,
    ocr_text: Option<&str>,
    image_base64: &str,
    mime: &str,
    max_tokens: u32,
) -> serde_json::Value {
    let mut user_text = prompt.trim().to_string();
    if let Some(ocr) = ocr_text.map(str::trim).filter(|t| !t.is_empty()) {
        // Cap the pasted-in OCR so a wall of text cannot crowd out the image.
        let capped: String = ocr.chars().take(2000).collect();
        user_text.push_str("\n\n");
        user_text.push_str("OCR:");
        user_text.push('\n');
        user_text.push_str(&capped);
    }
    serde_json::json!({
        "model": model,
        "max_tokens": max_tokens.max(16),
        "temperature": 0.2,
        "messages": [
            {
                "role": "system",
                "content": "You are a concise visual assistant embedded in a desktop screenshot tool. Answer in the language of the user's instruction."
            },
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": user_text},
                    {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{image_base64}")}}
                ]
            }
        ]
    })
}

/// Pull the assistant text out of a chat-completions reply. Accepts the string
/// form and the array-of-parts form (some gateways answer with the latter), and
/// turns an `error` object into a readable failure instead of an empty answer.
pub fn parse_response(body: &serde_json::Value) -> Result<String, String> {
    if let Some(api_error) = body.get("error") {
        let msg = api_error
            .get("message")
            .and_then(|v| v.as_str())
            .or_else(|| api_error.as_str())
            .unwrap_or("unknown error");
        return Err(err(ERR_RESPONSE, msg));
    }
    let content = body
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"));
    let text = match content {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(err(ERR_RESPONSE, "empty answer"));
    }
    Ok(text)
}

/// Analyse `image` with the configured vision model. Blocking: call from a
/// worker thread (the overlay and the CLI both do).
pub fn analyze(image: &RgbaImage, req: &AiRequest) -> Result<String, String> {
    let base = req.base_url.trim();
    if base.is_empty() || !base.starts_with("http") {
        return Err(err(ERR_URL, "base url must start with http(s)://"));
    }
    if req.model.trim().is_empty() {
        return Err(err(ERR_CONFIG, "no model configured"));
    }
    if req.api_key.trim().is_empty() && !is_local_endpoint(base) {
        return Err(err(ERR_KEY, "missing api key"));
    }
    if req.prompt.trim().is_empty() {
        return Err(err(ERR_CONFIG, "empty prompt"));
    }

    let bytes = prepare_image(image, req.max_side)?;
    let (mime, data) = if bytes.starts_with(&[0xFF, 0xD8]) {
        ("image/jpeg", bytes)
    } else {
        ("image/png", bytes)
    };
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &data);
    let body = build_body(
        req.model.trim(),
        req.prompt,
        req.ocr_text,
        &b64,
        mime,
        req.max_tokens,
    );

    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(
            req.timeout_secs.clamp(5, 300) as u64,
        ))
        .user_agent(concat!("PinSight/", env!("CARGO_PKG_VERSION")));
    if let Some(url) = req.proxy {
        if let Ok(p) = reqwest::Proxy::all(url) {
            builder = builder.proxy(p);
        }
    }
    let client = builder.build().map_err(|e| err(ERR_NETWORK, e))?;

    let mut post = client
        .post(chat_endpoint(base))
        .header("Content-Type", "application/json")
        .json(&body);
    if !req.api_key.trim().is_empty() {
        post = post.bearer_auth(req.api_key.trim());
    }
    let resp = post.send().map_err(|e| err(ERR_NETWORK, e))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| err(ERR_NETWORK, e))?;

    if !status.is_success() {
        // Prefer the endpoint's own message: "invalid api key" or "model not
        // found" is what the user has to act on, and HTTP 401 alone is not.
        // The body is not guaranteed to be JSON — a gateway error page is
        // plain HTML — so decode best-effort and fall back to a short snippet
        // instead of reporting a JSON parse error that hides the real cause.
        let detail = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| parse_response(&v).ok())
            .unwrap_or_else(|| snippet(&text));
        return Err(err(ERR_RESPONSE, format!("HTTP {status}: {detail}")));
    }

    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| err(ERR_RESPONSE, format!("HTTP {status}: {e}")))?;
    parse_response(&parsed)
}

/// A short, single-line excerpt of an unexpected body, for the error message.
/// Collapses whitespace (an HTML error page is mostly newlines) and caps the
/// length so a stray megabyte of markup cannot end up in a tooltip.
fn snippet(body: &str) -> String {
    let flat: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return "empty response body".into();
    }
    if flat.chars().count() <= 200 {
        return flat;
    }
    let cut: String = flat.chars().take(200).collect();
    format!("{cut}…")
}

/// Map a `TAG: detail` error from this module to a localised sentence. Unknown
/// tags are passed through unchanged so the raw detail still reaches the user.
pub fn ai_error_text(error: &str, t: &crate::i18n::Strings) -> String {
    let (tag, detail) = error.split_once(':').unwrap_or((error, ""));
    let detail = detail.trim();
    let message = match tag.trim() {
        ERR_CONFIG => t.ai_err_config,
        ERR_KEY => t.ai_err_key,
        ERR_URL => t.ai_err_url,
        ERR_NETWORK => t.ai_err_network,
        ERR_RESPONSE => t.ai_err_response,
        ERR_IMAGE => t.ai_err_image,
        _ => return error.to_string(),
    };
    if detail.is_empty() {
        message.to_string()
    } else {
        format!("{message} ({detail})")
    }
}

/// Model presets for the settings dropdown: `(label, base_url, model)`.
/// Every entry speaks the OpenAI chat-completions protocol.
pub const PRESETS: [(&str, &str, &str); 6] = [
    ("OpenAI", "https://api.openai.com/v1", "gpt-4o-mini"),
    (
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "openai/gpt-4o-mini",
    ),
    (
        "Alibaba DashScope (Qwen-VL)",
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
        "qwen-vl-plus",
    ),
    (
        "Zhipu GLM",
        "https://open.bigmodel.cn/api/paas/v4",
        "glm-4v-flash",
    ),
    (
        "Ollama (local)",
        "http://127.0.0.1:11434/v1",
        "llama3.2-vision",
    ),
    ("Custom", "", ""),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn endpoint_is_built_from_a_base_or_kept_when_complete() {
        assert_eq!(
            chat_endpoint("https://api.openai.com/v1"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_endpoint("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            chat_endpoint("https://x.y/v1/chat/completions"),
            "https://x.y/v1/chat/completions"
        );
        assert_eq!(
            chat_endpoint("http://127.0.0.1:11434/v1"),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
    }

    #[test]
    fn local_endpoints_do_not_need_a_key() {
        assert!(is_local_endpoint("http://127.0.0.1:11434/v1"));
        assert!(is_local_endpoint("http://localhost:1234/v1"));
        assert!(is_local_endpoint("http://[::1]:8080/v1"));
        assert!(!is_local_endpoint("https://api.openai.com/v1"));
        assert!(is_usable("http://127.0.0.1:11434/v1", "", "llava"));
        assert!(!is_usable("https://api.openai.com/v1", "", "gpt-4o-mini"));
        assert!(is_usable(
            "https://api.openai.com/v1",
            "sk-x",
            "gpt-4o-mini"
        ));
        assert!(!is_usable("https://api.openai.com/v1", "sk-x", "  "));
        assert!(!is_usable("api.openai.com", "sk-x", "gpt-4o-mini"));
    }

    #[test]
    fn image_is_bounded_by_max_side_keeping_aspect() {
        assert_eq!(fit_within(4000, 2000, 1600), (1600, 800));
        assert_eq!(fit_within(1000, 1000, 1600), (1000, 1000));
        assert_eq!(fit_within(800, 1600, 800), (400, 800));
        // Degenerate input must not produce a zero-sized image.
        assert_eq!(fit_within(0, 4000, 1600), (1, 1600));
        assert_eq!(fit_within(4000, 0, 1600), (1600, 1));
        // A tiny max_side is clamped rather than honoured.
        assert!(fit_within(4000, 3000, 1).0 >= 64);
    }

    #[test]
    fn body_carries_the_model_prompt_and_image() {
        let body = build_body(
            "gpt-4o-mini",
            "What is this?",
            None,
            "AAAA",
            "image/png",
            512,
        );
        assert_eq!(body["model"], "gpt-4o-mini");
        assert_eq!(body["max_tokens"], 512);
        let content = body["messages"][1]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "What is this?");
        assert_eq!(content[1]["type"], "image_url");
        assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AAAA");
        // max_tokens is floored so a 0 in the config cannot error every call.
        let floored = build_body("m", "p", None, "AA", "image/png", 0);
        assert_eq!(floored["max_tokens"], 16);
    }

    #[test]
    fn ocr_text_is_appended_and_capped() {
        let body = build_body(
            "m",
            "Explain",
            Some(&"字".repeat(5000)),
            "AA",
            "image/png",
            100,
        );
        let text = body["messages"][1]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("Explain"));
        assert!(text.contains("OCR:"));
        assert_eq!(text.chars().filter(|c| *c == '字').count(), 2000);
        // Whitespace-only OCR adds nothing at all.
        let clean = build_body("m", "Explain", Some("   "), "AA", "image/png", 100);
        assert_eq!(
            clean["messages"][1]["content"][0]["text"].as_str().unwrap(),
            "Explain"
        );
    }

    #[test]
    fn response_parses_string_and_part_array_forms() {
        let string_form = json!({"choices": [{"message": {"content": "  a cat  "}}]});
        assert_eq!(parse_response(&string_form).unwrap(), "a cat");
        let parts_form = json!({"choices": [{"message": {"content": [
            {"type": "text", "text": "a "}, {"type": "text", "text": "cat"}
        ]}}]});
        assert_eq!(parse_response(&parts_form).unwrap(), "a cat");
    }

    #[test]
    fn response_errors_are_surfaced_with_their_message() {
        let api_err = json!({"error": {"message": "invalid api key"}});
        let e = parse_response(&api_err).unwrap_err();
        assert!(e.starts_with(ERR_RESPONSE), "{e}");
        assert!(e.contains("invalid api key"), "{e}");
        // A 200 with no usable content is an error, never an empty bubble.
        let empty = json!({"choices": [{"message": {"content": "   "}}]});
        assert!(parse_response(&empty).is_err());
        assert!(parse_response(&json!({})).is_err());
    }

    #[test]
    fn analyze_validates_before_touching_the_network() {
        let img = RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 255]));
        let base = AiRequest {
            base_url: "https://api.openai.com/v1",
            api_key: "sk-test",
            model: "gpt-4o-mini",
            prompt: "what is this",
            max_tokens: 64,
            timeout_secs: 5,
            max_side: 512,
            ocr_text: None,
            proxy: None,
        };
        let no_url = AiRequest {
            base_url: "  ",
            ..base.clone()
        };
        assert!(analyze(&img, &no_url).unwrap_err().starts_with(ERR_URL));
        let no_model = AiRequest {
            model: " ",
            ..base.clone()
        };
        assert!(
            analyze(&img, &no_model)
                .unwrap_err()
                .starts_with(ERR_CONFIG)
        );
        let no_key = AiRequest {
            api_key: "",
            ..base.clone()
        };
        assert!(analyze(&img, &no_key).unwrap_err().starts_with(ERR_KEY));
        let no_prompt = AiRequest {
            prompt: "",
            ..base.clone()
        };
        assert!(
            analyze(&img, &no_prompt)
                .unwrap_err()
                .starts_with(ERR_CONFIG)
        );
    }

    /// Minimal one-shot HTTP server standing in for an OpenAI-compatible
    /// endpoint: captures the request body and answers with `reply`.
    fn mock_endpoint(
        reply: Value,
        status_line: &'static str,
    ) -> (
        String,
        std::sync::mpsc::Receiver<String>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            // Read headers, then exactly Content-Length bytes.
            let mut header_end = None;
            let mut content_length = 0usize;
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&raw[..pos]).to_string();
                        for line in head.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_length {
                        break;
                    }
                }
            }
            let end = header_end.unwrap_or(raw.len());
            let body = String::from_utf8_lossy(&raw[end..]).to_string();
            let _ = tx.send(body);
            let payload = reply.to_string();
            let head = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(payload.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://127.0.0.1:{port}/v1"), rx, handle)
    }

    #[test]
    fn analyze_posts_the_image_and_returns_the_answer() {
        let (base_url, rx, handle) = mock_endpoint(
            json!({"choices": [{"message": {"content": "a blue square"}}]}),
            "200 OK",
        );
        let img = RgbaImage::from_pixel(80, 40, image::Rgba([10, 20, 30, 255]));
        let req = AiRequest {
            base_url: &base_url,
            api_key: "",
            model: "vision-test",
            prompt: "what is this",
            max_tokens: 128,
            timeout_secs: 10,
            max_side: 512,
            ocr_text: None,
            proxy: None,
        };
        let answer = analyze(&img, &req).unwrap();
        assert_eq!(answer, "a blue square");

        // The request really carried the model, the prompt and the image.
        let sent: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
        assert_eq!(sent["model"], "vision-test");
        let content = sent["messages"][1]["content"].as_array().unwrap();
        assert_eq!(content[0]["text"], "what is this");
        let url = content[1]["image_url"]["url"].as_str().unwrap();
        assert!(url.starts_with("data:image/png;base64,"), "{url}");
        handle.join().unwrap();
    }

    #[test]
    fn analyze_surfaces_the_api_error_message_on_a_bad_key() {
        let (base_url, _rx, handle) = mock_endpoint(
            json!({"error": {"message": "Incorrect API key provided"}}),
            "401 Unauthorized",
        );
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let req = AiRequest {
            base_url: &base_url,
            api_key: "sk-wrong",
            model: "m",
            prompt: "p",
            max_tokens: 32,
            timeout_secs: 10,
            max_side: 256,
            ocr_text: None,
            proxy: None,
        };
        let err = analyze(&img, &req).unwrap_err();
        assert!(err.starts_with(ERR_RESPONSE), "{err}");
        assert!(err.contains("Incorrect API key provided"), "{err}");
        handle.join().unwrap();
    }

    #[test]
    fn a_non_json_error_body_is_reported_as_a_snippet_not_a_parse_failure() {
        // An HTML gateway error page must not be reported as "expected value
        // at line 1 column 1": the status plus the page is what the user needs.
        let (base_url, _rx, handle) = mock_endpoint(
            // Deliberately not JSON: the mock writes `Value::to_string()`s of
            // this, so build the reply as a plain string.
            serde_json::json!("<html><body>502 Bad Gateway</body></html>"),
            "502 Bad Gateway",
        );
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let req = AiRequest {
            base_url: &base_url,
            api_key: "sk-x",
            model: "m",
            prompt: "p",
            max_tokens: 32,
            timeout_secs: 10,
            max_side: 256,
            ocr_text: None,
            proxy: None,
        };
        let err = analyze(&img, &req).unwrap_err();
        assert!(err.starts_with(ERR_RESPONSE), "{err}");
        assert!(err.contains("502"), "{err}");
        // The snippet shows the body (the JSON-string quotes may survive).
        assert!(err.contains("Bad Gateway"), "{err}");
        handle.join().unwrap();
    }

    #[test]
    fn snippet_collapses_whitespace_and_caps_the_length() {
        assert_eq!(snippet("  a\n\n b  "), "a b");
        assert_eq!(snippet("   "), "empty response body");
        let long = snippet(&"字".repeat(500));
        assert!(long.ends_with('…'), "{long}");
        assert_eq!(long.chars().count(), 201);
    }

    #[test]
    fn analyze_reports_an_unreachable_endpoint_as_a_network_error() {
        // Bind and immediately drop, so the port is (almost certainly) closed —
        // a connection refused, not a hang.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let base_url = format!("http://127.0.0.1:{port}/v1");
        let req = AiRequest {
            base_url: &base_url,
            api_key: "",
            model: "m",
            prompt: "p",
            max_tokens: 32,
            timeout_secs: 5,
            max_side: 256,
            ocr_text: None,
            proxy: None,
        };
        let err = analyze(&img, &req).unwrap_err();
        assert!(err.starts_with(ERR_NETWORK), "{err}");
    }

    #[test]
    fn errors_map_to_localised_text() {
        let t = crate::i18n::Strings::get(crate::i18n::Lang::En);
        let text = ai_error_text("key: missing api key", t);
        assert!(text.contains(t.ai_err_key), "{text}");
        // Unknown tags keep the original string rather than swallowing it.
        assert_eq!(ai_error_text("weird: stuff", t), "weird: stuff");
    }

    #[test]
    fn prepare_image_downscales_and_encodes() {
        let big = RgbaImage::from_pixel(2400, 1200, image::Rgba([10, 20, 30, 255]));
        let bytes = prepare_image(&big, 800).unwrap();
        // PNG magic, and the encoded image really is 800 px wide.
        assert_eq!(&bytes[..4], &[0x89, b'P', b'N', b'G']);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!(decoded.width(), 800);
        assert_eq!(decoded.height(), 400);
    }

    #[test]
    fn prepare_image_falls_back_to_jpeg_when_png_is_too_large() {
        // Random noise does not compress: a 900×900 noise PNG is multi-MB.
        let mut img = RgbaImage::new(900, 900);
        let mut state: u32 = 0x1234_5678;
        for p in img.pixels_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let b = (state >> 24) as u8;
            p.0 = [b, b.wrapping_mul(3), b ^ 0x5A, 255];
        }
        let bytes = prepare_image(&img, 900).unwrap();
        assert!(
            bytes.starts_with(&[0xFF, 0xD8]),
            "expected a JPEG fallback, got {} bytes starting {:?}",
            bytes.len(),
            &bytes[..4.min(bytes.len())]
        );
    }
}
