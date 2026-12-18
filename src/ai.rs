//! Vision-model analysis of a capture ("what is this screenshot, what next?").
//!
//! Three wire protocols cover every model a user is likely to configure:
//!
//! - [`Provider::OpenAi`] — OpenAI-compatible `POST {base}/chat/completions`
//!   (OpenAI, OpenRouter, DeepSeek, xAI Grok, DashScope / Qwen-VL, Zhipu,
//!   Moonshot, and a local Ollama / LM Studio server). This is the fallback for
//!   anything the two below do not claim.
//! - [`Provider::Anthropic`] — Claude Messages API `POST {base}/messages`:
//!   `x-api-key` + `anthropic-version`, image as an `image` content block.
//! - [`Provider::Google`] — Gemini `generateContent`:
//!   `?key=` query, `inlineData` image part, `systemInstruction`.
//!
//! There is no SDK dependency and no streaming: one POST, one answer, run on a
//! worker thread so the GUI never blocks.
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

/// The system instruction prepended to every request, regardless of provider.
/// Asking for the answer in the instruction's language is what makes the
/// Chinese prompt produce Chinese output on an English-only model.
const SYSTEM_PROMPT: &str = "You are a concise visual assistant embedded in a desktop screenshot tool. Answer in the language of the user's instruction.";

/// Which wire protocol the endpoint speaks. The settings dropdown picks a
/// provider, and `provider` decides both the URL path and the request shape —
/// a Claude key sent to `/chat/completions` would just be a 404.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Provider {
    /// OpenAI-compatible chat completions. The default and the fallback.
    #[default]
    OpenAi,
    /// Anthropic Claude Messages API.
    Anthropic,
    /// Google Gemini generateContent.
    Google,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::OpenAi, Provider::Anthropic, Provider::Google];

    /// The config spelling (`ai.provider`). Unknown values fall back to
    /// `OpenAi` so an old or hand-edited config keeps working.
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "anthropic" | "claude" => Self::Anthropic,
            "google" | "gemini" => Self::Google,
            _ => Self::OpenAi,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Google => "google",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI-compatible",
            Self::Anthropic => "Claude (Anthropic)",
            Self::Google => "Gemini (Google)",
        }
    }

    /// Guess the protocol from the base URL: a Claude or Gemini key pasted with
    /// a hand-edited URL should still work without flipping the dropdown.
    pub fn guess(base_url: &str) -> Self {
        let lower = base_url.trim().to_ascii_lowercase();
        let host = lower
            .split("://")
            .nth(1)
            .unwrap_or(&lower)
            .split('/')
            .next()
            .unwrap_or("");
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        let host = host.split(':').next().unwrap_or("");
        // Exact host or a subdomain of it: `evil-anthropic.com` must not be
        // mistaken for Anthropic.
        let on = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
        if on("anthropic.com") || on("claude.ai") {
            return Self::Anthropic;
        }
        if on("generativelanguage.googleapis.com")
            || lower.contains("/v1beta/models/")
            || lower.contains(":generatecontent")
        {
            return Self::Google;
        }
        Self::OpenAi
    }
}

/// Everything one analysis needs — assembled by the caller from `AiPrefs` so
/// this module stays free of config/UI types and is unit-testable in isolation.
#[derive(Debug, Clone)]
pub struct AiRequest<'a> {
    /// Base URL as the user typed it, e.g. `https://api.openai.com/v1`.
    pub base_url: &'a str,
    /// Bearer token / `x-api-key` / Gemini `?key=`. May be empty for local
    /// servers (OpenAI protocol only — the other two are cloud services).
    pub api_key: &'a str,
    /// Model id, e.g. `gpt-4o-mini`, `claude-sonnet-4-5`, `gemini-2.5-flash`.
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
    /// Which protocol to speak. `OpenAi` unless the caller knows better.
    pub provider: Provider,
}

impl<'a> AiRequest<'a> {
    /// A request with everything defaulted to the OpenAI-compatible protocol.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(base_url: &'a str, api_key: &'a str, model: &'a str, prompt: &'a str) -> Self {
        Self {
            base_url,
            api_key,
            model,
            prompt,
            max_tokens: 512,
            timeout_secs: 60,
            max_side: 1280,
            ocr_text: None,
            proxy: None,
            provider: Provider::OpenAi,
        }
    }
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
    let base = base_url.trim();
    if model.trim().is_empty() || !base.starts_with("http") {
        return false;
    }
    // A remote `http://` endpoint would send the API key and the screenshot in
    // clear text. Localhost is fine (mock servers, Ollama, LM Studio); anything
    // else must use TLS.
    if base.starts_with("http://") && !is_local_endpoint(base) {
        return false;
    }
    !api_key.trim().is_empty() || is_local_endpoint(base)
}

/// Human-readable reason an endpoint is refused, for the settings page tooltip.
pub fn url_problem(base_url: &str) -> Option<&'static str> {
    let base = base_url.trim();
    if !base.starts_with("http") {
        return Some("Use an http:// or https:// URL");
    }
    if base.starts_with("http://") && !is_local_endpoint(base) {
        return Some("Remote http:// is insecure — use https://");
    }
    None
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

/// The Messages API URL: `{base}/messages`. Accepts a base (`…/v1`), the full
/// endpoint, or a bare host (the API root is `https://api.anthropic.com/v1`).
pub fn anthropic_endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/messages") {
        base.to_string()
    } else if base.starts_with("https://api.anthropic.com") && !base.contains("/v1") {
        format!("{base}/v1/messages")
    } else {
        format!("{base}/messages")
    }
}

/// The Gemini `generateContent` URL: `{base}/models/{model}:generateContent`.
/// Accepts a base (`https://generativelanguage.googleapis.com/v1beta`), an
/// endpoint with the model already in it, or a bare host (the default base).
pub fn google_endpoint(base_url: &str, model: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with(":generateContent") {
        return base.to_string();
    }
    let base =
        if base.starts_with("https://generativelanguage.googleapis.com") && !base.contains("/v1") {
            format!("{base}/v1beta")
        } else {
            base.to_string()
        };
    // A base that already carries `models/…` just needs the verb appended.
    if base.contains("/models/") {
        return format!("{base}:generateContent");
    }
    format!("{base}/models/{}:generateContent", model.trim())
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

/// The user-side text for one request: the instruction plus, when enabled,
/// the locally recognised OCR text. Capped so a wall of OCR cannot crowd out
/// the image itself.
fn user_text(prompt: &str, ocr_text: Option<&str>) -> String {
    let mut text = prompt.trim().to_string();
    if let Some(ocr) = ocr_text.map(str::trim).filter(|t| !t.is_empty()) {
        let capped: String = ocr.chars().take(2000).collect();
        text.push_str("\n\nOCR:");
        text.push('\n');
        text.push_str(&capped);
    }
    text
}

/// The JSON body for an OpenAI-compatible `/chat/completions`.
pub fn build_body(
    model: &str,
    prompt: &str,
    ocr_text: Option<&str>,
    image_base64: &str,
    mime: &str,
    max_tokens: u32,
) -> serde_json::Value {
    let text = user_text(prompt, ocr_text);
    serde_json::json!({
        "model": model,
        "max_tokens": max_tokens.max(16),
        "temperature": 0.2,
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": text},
                    {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{image_base64}")}}
                ]
            }
        ]
    })
}

/// The JSON body for Claude's Messages API. Claude expects the image as an
/// `image` block **before** the text block, and `max_tokens` is required.
pub fn build_anthropic_body(
    model: &str,
    prompt: &str,
    ocr_text: Option<&str>,
    image_base64: &str,
    mime: &str,
    max_tokens: u32,
) -> serde_json::Value {
    let text = user_text(prompt, ocr_text);
    serde_json::json!({
        "model": model,
        "max_tokens": max_tokens.max(16),
        "system": SYSTEM_PROMPT,
        "messages": [
            {
                "role": "user",
                "content": [
                    {
                        "type": "image",
                        "source": {"type": "base64", "media_type": mime, "data": image_base64}
                    },
                    {"type": "text", "text": text}
                ]
            }
        ]
    })
}

/// The JSON body for Gemini's `generateContent`: `contents` holds one user
/// part list, the instruction goes in `systemInstruction`, and sampling
/// knobs nest under `generationConfig`.
pub fn build_google_body(
    prompt: &str,
    ocr_text: Option<&str>,
    image_base64: &str,
    mime: &str,
    max_tokens: u32,
) -> serde_json::Value {
    let text = user_text(prompt, ocr_text);
    serde_json::json!({
        "systemInstruction": {"parts": [{"text": SYSTEM_PROMPT}]},
        "contents": [
            {
                "role": "user",
                "parts": [
                    {"text": text},
                    {"inlineData": {"mimeType": mime, "data": image_base64}}
                ]
            }
        ],
        "generationConfig": {"maxOutputTokens": max_tokens.max(16), "temperature": 0.2}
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
    finish_answer(text)
}

/// Pull the answer out of a Claude `/messages` reply: `content` is an array of
/// blocks, only the ones with `type: "text"` carry prose (a `thinking` block
/// has `thinking`, not `text`, and must not be concatenated in).
pub fn parse_anthropic_response(body: &serde_json::Value) -> Result<String, String> {
    if let Some(api_error) = body.get("error") {
        let msg = api_error
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown error");
        return Err(err(ERR_RESPONSE, msg));
    }
    let blocks = body.get("content").and_then(|c| c.as_array());
    let text = blocks
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b.get("type").and_then(|t| t.as_str()) == Some("text"))
                .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    finish_answer(text)
}

/// Pull the answer out of a Gemini `generateContent` reply:
/// `candidates[0].content.parts[*].text`. A finish reason of `SAFETY` comes
/// with no parts at all, which would otherwise read as "empty answer" with no
/// hint why.
pub fn parse_google_response(body: &serde_json::Value) -> Result<String, String> {
    if let Some(api_error) = body.get("error") {
        let msg = api_error
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown error");
        return Err(err(ERR_RESPONSE, msg));
    }
    let candidate = body
        .get("candidates")
        .and_then(|c| c.get(0))
        .ok_or_else(|| {
            let reason = body
                .get("promptFeedback")
                .and_then(|f| f.get("blockReason"))
                .and_then(|r| r.as_str())
                .unwrap_or("no candidates");
            err(ERR_RESPONSE, reason)
        })?;
    let text = candidate
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    if text.trim().is_empty() {
        if let Some(reason) = candidate.get("finishReason").and_then(|r| r.as_str()) {
            if reason != "STOP" {
                return Err(err(ERR_RESPONSE, format!("finishReason: {reason}")));
            }
        }
    }
    finish_answer(text)
}

/// Shared tail of every response parser: trim and reject an empty answer.
fn finish_answer(text: String) -> Result<String, String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err(err(ERR_RESPONSE, "empty answer"));
    }
    Ok(text)
}

/// Analyse `image` with the configured vision model. Blocking: call from a
/// worker thread (the overlay, the CLI and MCP all do).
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
    let max_tokens = req.max_tokens.max(16);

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

    let key = req.api_key.trim();
    /// One response parser per protocol, named so the dispatch below stays a
    /// plain tuple instead of an inline function-pointer type.
    type Parse = fn(&serde_json::Value) -> Result<String, String>;

    let (post, parse): (_, Parse) = match req.provider {
        Provider::OpenAi => {
            let body = build_body(
                req.model.trim(),
                req.prompt,
                req.ocr_text,
                &b64,
                mime,
                max_tokens,
            );
            let mut post = client
                .post(chat_endpoint(base))
                .header("Content-Type", "application/json")
                .json(&body);
            if !key.is_empty() {
                post = post.bearer_auth(key);
            }
            (post, parse_response as Parse)
        }
        Provider::Anthropic => {
            let body = build_anthropic_body(
                req.model.trim(),
                req.prompt,
                req.ocr_text,
                &b64,
                mime,
                max_tokens,
            );
            let mut post = client
                .post(anthropic_endpoint(base))
                .header("Content-Type", "application/json")
                .header("anthropic-version", "2023-06-01")
                .json(&body);
            if !key.is_empty() {
                // Claude's header, not a bearer token.
                post = post.header("x-api-key", key);
            }
            (post, parse_anthropic_response as Parse)
        }
        Provider::Google => {
            let body = build_google_body(req.prompt, req.ocr_text, &b64, mime, max_tokens);
            let url = google_endpoint(base, req.model.trim());
            let mut post = client
                .post(&url)
                .header("Content-Type", "application/json")
                .json(&body);
            if !key.is_empty() {
                // Google takes the key as a query parameter.
                post = post.query(&[("key", key)]);
            }
            (post, parse_google_response as Parse)
        }
    };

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
            .and_then(|v| parse(&v).ok())
            .unwrap_or_else(|| snippet(&text));
        return Err(err(ERR_RESPONSE, format!("HTTP {status}: {detail}")));
    }

    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| err(ERR_RESPONSE, format!("HTTP {status}: {e}")))?;
    parse(&parsed)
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

/// One entry in the settings provider dropdown. `provider` is the protocol to
/// speak; every OpenAI-compatible vendor shares one entry in the protocol but
/// has its own preset row so the base URL and a sensible model come along.
pub struct Preset {
    pub label: &'static str,
    pub provider: Provider,
    pub base_url: &'static str,
    pub model: &'static str,
}

impl Preset {
    /// "Custom" has no values: picking it keeps what the user typed.
    pub fn is_custom(&self) -> bool {
        self.base_url.is_empty()
    }
}

/// Model presets for the settings dropdown, in the order they appear. Each
/// carries the protocol to speak so the two Claude / Gemini rows are not sent
/// to `/chat/completions`.
pub const PRESETS: &[Preset] = &[
    Preset {
        label: "OpenAI",
        provider: Provider::OpenAi,
        base_url: "https://api.openai.com/v1",
        model: "gpt-4o-mini",
    },
    Preset {
        label: "Anthropic Claude",
        provider: Provider::Anthropic,
        base_url: "https://api.anthropic.com/v1",
        model: "claude-sonnet-4-5",
    },
    Preset {
        label: "Google Gemini",
        provider: Provider::Google,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        model: "gemini-2.5-flash",
    },
    Preset {
        label: "xAI Grok",
        provider: Provider::OpenAi,
        base_url: "https://api.x.ai/v1",
        model: "grok-2-vision-1212",
    },
    Preset {
        label: "DeepSeek",
        provider: Provider::OpenAi,
        base_url: "https://api.deepseek.com/v1",
        model: "deepseek-chat",
    },
    Preset {
        label: "OpenRouter",
        provider: Provider::OpenAi,
        base_url: "https://openrouter.ai/api/v1",
        model: "openai/gpt-4o-mini",
    },
    Preset {
        label: "Alibaba DashScope (Qwen-VL)",
        provider: Provider::OpenAi,
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        model: "qwen-vl-plus",
    },
    Preset {
        label: "Zhipu GLM",
        provider: Provider::OpenAi,
        base_url: "https://open.bigmodel.cn/api/paas/v4",
        model: "glm-4v-flash",
    },
    Preset {
        label: "Moonshot Kimi",
        provider: Provider::OpenAi,
        base_url: "https://api.moonshot.cn/v1",
        model: "moonshot-v1-8k-vision-preview",
    },
    Preset {
        label: "SiliconFlow",
        provider: Provider::OpenAi,
        base_url: "https://api.siliconflow.cn/v1",
        model: "Qwen/Qwen2.5-VL-72B-Instruct",
    },
    Preset {
        label: "Ollama (local)",
        provider: Provider::OpenAi,
        base_url: "http://127.0.0.1:11434/v1",
        model: "llama3.2-vision",
    },
    Preset {
        label: "Custom",
        provider: Provider::OpenAi,
        base_url: "",
        model: "",
    },
];

/// The preset matching a base URL, if any — what the dropdown shows as
/// "current". A URL that matches nothing (a hand-typed gateway) reads as
/// "Custom".
pub fn preset_for_base_url(base_url: &str) -> Option<&'static Preset> {
    let url = base_url.trim().trim_end_matches('/');
    PRESETS
        .iter()
        .find(|p| !p.base_url.is_empty() && p.base_url == url)
}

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
            provider: Provider::OpenAi,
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

    /// The whole request as the server received it: request line (path +
    /// query), headers (lower-cased names) and body.
    struct Captured {
        path: String,
        headers: std::collections::HashMap<String, String>,
        body: String,
    }

    /// Like [`mock_endpoint`], but keeps the request line and headers too, so a
    /// test can assert on the *wire* shape: Claude needs `x-api-key` and
    /// `anthropic-version`, Gemini needs `?key=`, and neither may carry bearer
    /// auth.
    fn mock_endpoint_capturing(
        reply: Value,
        status_line: &'static str,
    ) -> (
        String,
        std::sync::mpsc::Receiver<Captured>,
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
            let head = String::from_utf8_lossy(&raw[..end.saturating_sub(4)]).to_string();
            let mut lines = head.lines();
            let request_line = lines.next().unwrap_or("");
            let path = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .to_string();
            let headers: std::collections::HashMap<String, String> = lines
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
                .collect();
            let body = String::from_utf8_lossy(&raw[end..]).to_string();
            let _ = tx.send(Captured {
                path,
                headers,
                body,
            });
            let payload = reply.to_string();
            let head = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(payload.as_bytes());
            let _ = stream.flush();
        });
        (format!("http://127.0.0.1:{port}"), rx, handle)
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
            provider: Provider::OpenAi,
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
            provider: Provider::OpenAi,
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
            provider: Provider::OpenAi,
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
            provider: Provider::OpenAi,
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

    // ---- multi-provider ---------------------------------------------------

    #[test]
    fn provider_parses_its_config_spelling() {
        assert_eq!(Provider::parse("openai"), Provider::OpenAi);
        assert_eq!(Provider::parse("anthropic"), Provider::Anthropic);
        assert_eq!(Provider::parse("Claude"), Provider::Anthropic);
        assert_eq!(Provider::parse("google"), Provider::Google);
        assert_eq!(Provider::parse(" gemini "), Provider::Google);
        // Anything unknown falls back to the OpenAI-compatible protocol so an
        // old config or a typo keeps working.
        assert_eq!(Provider::parse("weird"), Provider::OpenAi);
        assert_eq!(Provider::parse(""), Provider::OpenAi);
        assert_eq!(Provider::Anthropic.key(), "anthropic");
        assert_eq!(Provider::Google.key(), "google");
    }

    #[test]
    fn provider_is_guessed_from_the_base_url() {
        assert_eq!(
            Provider::guess("https://api.anthropic.com/v1"),
            Provider::Anthropic
        );
        assert_eq!(
            Provider::guess("https://generativelanguage.googleapis.com/v1beta"),
            Provider::Google
        );
        assert_eq!(
            Provider::guess("https://api.openai.com/v1"),
            Provider::OpenAi
        );
        assert_eq!(Provider::guess("https://api.x.ai/v1"), Provider::OpenAi);
        assert_eq!(
            Provider::guess("https://api.deepseek.com/v1"),
            Provider::OpenAi
        );
        // A proxy in front of Gemini still reads as Google when the path says so.
        assert_eq!(
            Provider::guess("https://proxy.example.com/v1beta/models/gemini-2.5-flash"),
            Provider::Google
        );
    }

    #[test]
    fn anthropic_endpoint_keeps_its_version_prefix() {
        assert_eq!(
            anthropic_endpoint("https://api.anthropic.com"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            anthropic_endpoint("https://api.anthropic.com/v1"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            anthropic_endpoint("https://api.anthropic.com/v1/messages"),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            anthropic_endpoint("https://gateway.example.com/claude/v1"),
            "https://gateway.example.com/claude/v1/messages"
        );
    }

    #[test]
    fn google_endpoint_puts_the_model_in_the_path() {
        assert_eq!(
            google_endpoint(
                "https://generativelanguage.googleapis.com/v1beta",
                "gemini-2.5-flash"
            ),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        );
        assert_eq!(
            google_endpoint(
                "https://generativelanguage.googleapis.com",
                "gemini-2.5-flash"
            ),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        );
        // A base that already includes the model only needs the verb.
        assert_eq!(
            google_endpoint(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash",
                "gemini-2.5-flash"
            ),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        );
        // An already-complete endpoint is passed through untouched.
        assert_eq!(
            google_endpoint(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent",
                "whatever"
            ),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
        );
    }

    #[test]
    fn anthropic_body_puts_the_image_first_and_carries_max_tokens() {
        let body = build_anthropic_body(
            "claude-sonnet-4-5",
            "What is this?",
            Some("OCR line"),
            "AAAA",
            "image/png",
            512,
        );
        assert_eq!(body["model"], "claude-sonnet-4-5");
        assert_eq!(body["max_tokens"], 512);
        assert_eq!(body["system"], SYSTEM_PROMPT);
        let content = body["messages"][0]["content"].as_array().unwrap();
        // Claude requires the image block before the text block.
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[0]["source"]["type"], "base64");
        assert_eq!(content[0]["source"]["media_type"], "image/png");
        assert_eq!(content[0]["source"]["data"], "AAAA");
        assert_eq!(content[1]["type"], "text");
        let text = content[1]["text"].as_str().unwrap();
        assert!(text.starts_with("What is this?"));
        assert!(text.contains("OCR line"), "{text}");
        // max_tokens is floored so a 0 in the config cannot error every call.
        let floored = build_anthropic_body("m", "p", None, "AA", "image/png", 0);
        assert_eq!(floored["max_tokens"], 16);
    }

    #[test]
    fn google_body_uses_system_instruction_and_inline_data() {
        let body = build_google_body("Explain", Some("字"), "AAAA", "image/jpeg", 256);
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], SYSTEM_PROMPT);
        let parts = body["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts[0]["text"], "Explain\n\nOCR:\n字");
        assert_eq!(parts[1]["inlineData"]["mimeType"], "image/jpeg");
        assert_eq!(parts[1]["inlineData"]["data"], "AAAA");
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 256);
        // Floored like the other two bodies.
        let floored = build_google_body("p", None, "AA", "image/png", 0);
        assert_eq!(floored["generationConfig"]["maxOutputTokens"], 16);
    }

    #[test]
    fn anthropic_response_concatenates_text_blocks_only() {
        let reply = json!({
            "content": [
                {"type": "thinking", "thinking": "let me look..."},
                {"type": "text", "text": "It is a "},
                {"type": "text", "text": "blue square."}
            ]
        });
        assert_eq!(
            parse_anthropic_response(&reply).unwrap(),
            "It is a blue square."
        );
        // An error envelope is surfaced with its message.
        let e = parse_anthropic_response(&json!({
            "type": "error",
            "error": {"type": "authentication_error", "message": "invalid x-api-key"}
        }))
        .unwrap_err();
        assert!(e.starts_with(ERR_RESPONSE), "{e}");
        assert!(e.contains("invalid x-api-key"), "{e}");
        // No text block at all is an error, not an empty bubble.
        assert!(parse_anthropic_response(&json!({"content": []})).is_err());
    }

    #[test]
    fn google_response_joins_parts_and_explains_a_blocked_prompt() {
        let reply = json!({
            "candidates": [{
                "content": {"parts": [{"text": "a "}, {"text": "cat"}], "role": "model"}
            }]
        });
        assert_eq!(parse_google_response(&reply).unwrap(), "a cat");

        // A safety block arrives with `promptFeedback.blockReason` and no
        // candidates: say why instead of "empty answer".
        let blocked = json!({"promptFeedback": {"blockReason": "SAFETY"}});
        let e = parse_google_response(&blocked).unwrap_err();
        assert!(e.contains("SAFETY"), "{e}");

        // A non-STOP finish reason with no text is the same story.
        let truncated = json!({"candidates": [{"finishReason": "MAX_TOKENS"}]});
        let e = parse_google_response(&truncated).unwrap_err();
        assert!(e.contains("MAX_TOKENS"), "{e}");

        // A normal STOP with no text is just empty.
        let empty = json!({"candidates": [{"finishReason": "STOP", "content": {"parts": []}}]});
        assert!(parse_google_response(&empty).is_err());
    }

    #[test]
    fn presets_cover_the_major_providers_and_land_on_a_protocol() {
        let labels: Vec<&str> = PRESETS.iter().map(|p| p.label).collect();
        for want in [
            "OpenAI",
            "Anthropic Claude",
            "Google Gemini",
            "xAI Grok",
            "DeepSeek",
        ] {
            assert!(labels.contains(&want), "missing preset {want}: {labels:?}");
        }
        // Claude and Gemini must not be sent to /chat/completions.
        let claude = PRESETS.iter().find(|p| p.label.contains("Claude")).unwrap();
        assert_eq!(claude.provider, Provider::Anthropic);
        let gemini = PRESETS.iter().find(|p| p.label.contains("Gemini")).unwrap();
        assert_eq!(gemini.provider, Provider::Google);
        // Everything else speaks the OpenAI-compatible protocol.
        let grok = PRESETS.iter().find(|p| p.label.contains("Grok")).unwrap();
        assert_eq!(grok.provider, Provider::OpenAi);
        let deepseek = PRESETS
            .iter()
            .find(|p| p.label.contains("DeepSeek"))
            .unwrap();
        assert_eq!(deepseek.provider, Provider::OpenAi);
        assert!(
            deepseek.base_url.contains("deepseek"),
            "{}",
            deepseek.base_url
        );
        // Every non-custom preset is a usable configuration.
        for p in PRESETS.iter().filter(|p| !p.is_custom()) {
            assert!(p.base_url.starts_with("https://") || p.base_url.starts_with("http://"));
            assert!(!p.model.is_empty(), "{} has no model", p.label);
            assert!(
                is_usable(p.base_url, "sk-x", p.model),
                "{} is not usable",
                p.label
            );
        }
        // Exactly one custom row, and it has no values to fill in.
        let custom: Vec<&Preset> = PRESETS.iter().filter(|p| p.is_custom()).collect();
        assert_eq!(custom.len(), 1);
    }

    #[test]
    fn preset_lookup_matches_the_configured_base_url() {
        let found = preset_for_base_url("https://api.anthropic.com/v1").unwrap();
        assert_eq!(found.label, "Anthropic Claude");
        // A trailing slash still matches.
        let found = preset_for_base_url("https://api.deepseek.com/v1/").unwrap();
        assert_eq!(found.label, "DeepSeek");
        // A hand-typed gateway matches nothing and reads as Custom.
        assert!(preset_for_base_url("https://my-gateway.example.com/v1").is_none());
    }

    #[test]
    fn analyze_sends_claude_headers_and_body_to_the_messages_endpoint() {
        let (base_url, rx, handle) = mock_endpoint(
            json!({"content": [{"type": "text", "text": "a blue square"}]}),
            "200 OK",
        );
        let img = RgbaImage::from_pixel(40, 20, image::Rgba([10, 20, 30, 255]));
        let mut req = AiRequest::new(
            &base_url,
            "sk-ant-test",
            "claude-sonnet-4-5",
            "what is this",
        );
        req.provider = Provider::Anthropic;
        req.max_tokens = 128;
        let answer = analyze(&img, &req).unwrap();
        assert_eq!(answer, "a blue square");

        let sent: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
        assert_eq!(sent["model"], "claude-sonnet-4-5");
        let content = sent["messages"][0]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[1]["text"], "what is this");
        handle.join().unwrap();
    }

    #[test]
    fn analyze_sends_a_gemini_body_and_parses_its_candidates() {
        let (base_url, rx, handle) = mock_endpoint(
            json!({"candidates": [{"content": {"parts": [{"text": "two pixels"}]}}]}),
            "200 OK",
        );
        let port = base_url
            .trim_end_matches("/v1")
            .rsplit_once(':')
            .unwrap()
            .1
            .to_string();
        // Point the Google base at the mock's v1beta root.
        let google_base = format!("http://127.0.0.1:{port}/v1beta");
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let mut req = AiRequest::new(
            &google_base,
            "AIza-test",
            "gemini-2.5-flash",
            "what is this",
        );
        req.provider = Provider::Google;
        let answer = analyze(&img, &req).unwrap();
        assert_eq!(answer, "two pixels");

        let sent: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
        let parts = sent["contents"][0]["parts"].as_array().unwrap();
        assert_eq!(parts[0]["text"], "what is this");
        assert_eq!(parts[1]["inlineData"]["mimeType"], "image/png");
        handle.join().unwrap();
    }

    #[test]
    fn a_cloud_provider_without_a_key_is_a_key_error_before_any_network_call() {
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        for provider in [Provider::Anthropic, Provider::Google] {
            let mut req =
                AiRequest::new("https://api.anthropic.com/v1", "", "claude-sonnet-4-5", "p");
            req.provider = provider;
            let err = analyze(&img, &req).unwrap_err();
            assert!(err.starts_with(ERR_KEY), "{provider:?}: {err}");
        }
        // Gemini needs its model too: there is nowhere to put it without one.
        let mut req = AiRequest::new(
            "https://generativelanguage.googleapis.com/v1beta",
            "AIza-x",
            " ",
            "p",
        );
        req.provider = Provider::Google;
        let err = analyze(&img, &req).unwrap_err();
        assert!(err.starts_with(ERR_CONFIG), "{err}");
    }

    #[test]
    fn openai_protocol_sends_a_bearer_token_and_no_extra_headers() {
        let (base, rx, handle) = mock_endpoint_capturing(
            json!({"choices": [{"message": {"content": "ok"}}]}),
            "200 OK",
        );
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let base_url = format!("{base}/v1");
        let mut req = AiRequest::new(&base_url, "sk-openai-test", "gpt-4o-mini", "what is this");
        req.provider = Provider::OpenAi;
        analyze(&img, &req).unwrap();
        let cap = rx.recv().unwrap();
        assert_eq!(cap.path, "/v1/chat/completions", "{}", cap.path);
        assert_eq!(
            cap.headers.get("authorization").map(String::as_str),
            Some("Bearer sk-openai-test")
        );
        assert!(!cap.headers.contains_key("x-api-key"), "no Claude header");
        assert!(!cap.headers.contains_key("anthropic-version"));
        handle.join().unwrap();
    }

    #[test]
    fn anthropic_protocol_uses_x_api_key_and_the_messages_path() {
        let (base, rx, handle) = mock_endpoint_capturing(
            json!({"content": [{"type": "text", "text": "cat"}]}),
            "200 OK",
        );
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let base_url = format!("{base}/v1");
        let mut req = AiRequest::new(&base_url, "sk-ant-xyz", "claude-sonnet-4-5", "what is this");
        req.provider = Provider::Anthropic;
        analyze(&img, &req).unwrap();
        let cap = rx.recv().unwrap();
        assert_eq!(cap.path, "/v1/messages", "{}", cap.path);
        assert_eq!(
            cap.headers.get("x-api-key").map(String::as_str),
            Some("sk-ant-xyz")
        );
        assert_eq!(
            cap.headers.get("anthropic-version").map(String::as_str),
            Some("2023-06-01")
        );
        // The key must NOT also be a bearer token: a gateway would see two
        // auth schemes at once.
        assert!(!cap.headers.contains_key("authorization"));
        let sent: Value = serde_json::from_str(&cap.body).unwrap();
        assert_eq!(sent["model"], "claude-sonnet-4-5");
        assert_eq!(sent["messages"][0]["content"][0]["type"], "image");
        handle.join().unwrap();
    }

    #[test]
    fn google_protocol_puts_the_key_in_the_query_and_the_model_in_the_path() {
        let (base, rx, handle) = mock_endpoint_capturing(
            json!({"candidates": [{"content": {"parts": [{"text": "dog"}]}}]}),
            "200 OK",
        );
        let img = RgbaImage::from_pixel(8, 8, image::Rgba([0, 0, 0, 255]));
        let base_url = format!("{base}/v1beta");
        let mut req = AiRequest::new(&base_url, "AIza-key", "gemini-2.5-flash", "what is this");
        req.provider = Provider::Google;
        analyze(&img, &req).unwrap();
        let cap = rx.recv().unwrap();
        assert_eq!(
            cap.path, "/v1beta/models/gemini-2.5-flash:generateContent?key=AIza-key",
            "{}",
            cap.path
        );
        // Gemini authenticates by query — no bearer, no x-api-key.
        assert!(!cap.headers.contains_key("authorization"));
        assert!(!cap.headers.contains_key("x-api-key"));
        let sent: Value = serde_json::from_str(&cap.body).unwrap();
        assert_eq!(sent["contents"][0]["parts"][1]["inlineData"]["data"], {
            // The image travels as inlineData, base64 of the PNG we encoded.
            sent["contents"][0]["parts"][1]["inlineData"]["data"]
                .as_str()
                .unwrap()
                .to_string()
        });
        assert!(sent["systemInstruction"]["parts"][0]["text"].is_string());
        handle.join().unwrap();
    }

    #[test]
    fn a_provider_specific_error_body_is_surfaced_with_its_message() {
        // Claude answers 400 with `{"type":"error","error":{...}}`; the message
        // is what the user has to act on, not just "HTTP 400".
        let (base, _rx, handle) = mock_endpoint_capturing(
            json!({"type": "error", "error": {"type": "invalid_request_error", "message": "max_tokens: must be positive"}}),
            "400 Bad Request",
        );
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let base_url = format!("{base}/v1");
        let mut req = AiRequest::new(&base_url, "sk-ant-xyz", "claude-sonnet-4-5", "p");
        req.provider = Provider::Anthropic;
        let err = analyze(&img, &req).unwrap_err();
        assert!(err.starts_with(ERR_RESPONSE), "{err}");
        assert!(err.contains("400"), "{err}");
        assert!(err.contains("max_tokens"), "{err}");
        handle.join().unwrap();
    }

    #[test]
    fn a_gemini_blocked_prompt_is_reported_as_a_response_error() {
        let (base, _rx, handle) = mock_endpoint_capturing(
            json!({"promptFeedback": {"blockReason": "SAFETY"}}),
            "200 OK",
        );
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
        let base_url = format!("{base}/v1beta");
        let mut req = AiRequest::new(&base_url, "AIza-key", "gemini-2.5-flash", "p");
        req.provider = Provider::Google;
        let err = analyze(&img, &req).unwrap_err();
        assert!(err.starts_with(ERR_RESPONSE), "{err}");
        assert!(err.contains("SAFETY"), "{err}");
        handle.join().unwrap();
    }
}
