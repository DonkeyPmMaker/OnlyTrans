use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiCompatConfig {
    pub provider_id: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub split_identifier: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchBlockInput {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchBlockOutput {
    pub id: String,
    pub translated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String, // "system" | "user" | "assistant"
    pub content: String,
}

/// Detect whether input text is predominantly Chinese (excluding Japanese kana & Korean hangul).
pub fn is_predominantly_chinese(text: &str) -> bool {
    let mut han_count = 0usize;
    let mut other_letter_count = 0usize;
    let mut has_kana_or_hangul = false;

    for ch in text.chars() {
        let cp = ch as u32;
        if (0x3040..=0x30FF).contains(&cp) || (0xAC00..=0xD7AF).contains(&cp) {
            has_kana_or_hangul = true;
        } else if (0x4E00..=0x9FFF).contains(&cp) || (0x3400..=0x4DBF).contains(&cp) {
            han_count += 1;
        } else if ch.is_alphabetic() {
            other_letter_count += 1;
        }
    }

    if has_kana_or_hangul || han_count == 0 {
        return false;
    }
    let total = han_count + other_letter_count;
    total > 0 && (han_count as f32 / total as f32) >= 0.3
}

/// Resolve the effective target language:
/// - When `configured_target` is `"auto"` (smart bidirectional ZH <-> EN):
///   Chinese text translates to English (`"en"`), and English/other languages translate to Simplified Chinese (`"zh-CN"`).
/// - Otherwise respect the explicitly chosen target language.
pub fn resolve_effective_target_lang(text: &str, configured_target: &str) -> String {
    let trimmed = configured_target.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        if is_predominantly_chinese(text) {
            "en".to_string()
        } else {
            "zh-CN".to_string()
        }
    } else {
        trimmed.to_string()
    }
}

/// Split camelCase / snake_case / kebab-case identifiers for developer-friendly translation.
pub fn preprocess_identifier(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.contains(' ') || trimmed.len() > 80 {
        return trimmed.to_string();
    }
    let mut out = String::with_capacity(trimmed.len() + 8);
    let chars: Vec<char> = trimmed.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '-' {
            out.push(' ');
            continue;
        }
        if i > 0 && c.is_uppercase() && chars[i - 1].is_lowercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

pub fn is_local_endpoint(base_url: &str) -> bool {
    let lower = base_url.trim().to_ascii_lowercase();
    lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("https://localhost")
        || lower.starts_with("https://127.0.0.1")
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .context("failed to build HTTP client")
}

/// Verify that the configured OpenAI-compatible endpoint responds to a tiny translation request.
pub async fn test_openai_connection(cfg: &OpenAiCompatConfig, target_lang: &str) -> Result<String> {
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let effective_target = resolve_effective_target_lang("Hello", target_lang);
    let body = serde_json::json!({
        "model": cfg.model,
        "temperature": 0.0,
        "max_tokens": 32,
        "messages": [
            {
                "role": "system",
                "content": format!("Translate the user text into {}. Output only the translation.", effective_target)
            },
            { "role": "user", "content": "Hello" }
        ]
    });

    let client = build_http_client(15)?;
    let mut req_builder = client.post(&url).json(&body);
    if !cfg.api_key.trim().is_empty() {
        req_builder = req_builder.bearer_auth(&cfg.api_key);
    }

    let resp = req_builder
        .send()
        .await
        .context("无法连接到翻译接口，请检查 Base URL 或网络")?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        let snippet: String = err_body.chars().take(180).collect();
        anyhow::bail!("HTTP {status}: {snippet}");
    }

    let json: serde_json::Value = resp.json().await.context("接口返回的不是合法 JSON")?;
    let content = json["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    Ok(content)
}

/// Stream translation chunks from any OpenAI-compatible chat completions endpoint.
pub async fn translate_openai_stream<F>(
    cfg: &OpenAiCompatConfig,
    req: &TranslateRequest,
    mut on_chunk: F,
) -> Result<String>
where
    F: FnMut(&str) + Send,
{
    let text = if req.split_identifier {
        preprocess_identifier(&req.text)
    } else {
        req.text.clone()
    };

    let effective_target = resolve_effective_target_lang(&text, &req.target_lang);
    let url = format!(
        "{}/chat/completions",
        cfg.base_url.trim_end_matches('/')
    );
    let system_prompt = format!(
        "You are a concise, accurate translator. Translate the user text from {} to {}. Output only the translated result without explanations.",
        req.source_lang, effective_target
    );

    let body = serde_json::json!({
        "model": cfg.model,
        "stream": true,
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": text }
        ]
    });

    let client = build_http_client(60)?;
    let mut req_builder = client.post(&url).json(&body);
    if !cfg.api_key.trim().is_empty() {
        req_builder = req_builder.bearer_auth(&cfg.api_key);
    }
    let resp = req_builder
        .send()
        .await
        .context("failed to send translation request")?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        let snippet: String = err_body.chars().take(180).collect();
        anyhow::bail!("translation provider returned HTTP {status}: {snippet}");
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    let mut full = String::new();

    while let Some(item) = stream.next().await {
        let bytes = item?;
        buffer.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim().to_string();
            buffer.drain(..=pos);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data == "[DONE]" || data.is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(data) {
                    if let Some(delta) = v["choices"][0]["delta"]["content"].as_str() {
                        full.push_str(delta);
                        on_chunk(delta);
                    }
                }
            }
        }
    }

    Ok(full)
}

/// Multi-turn streaming chat with any OpenAI-compatible chat completions endpoint.
pub async fn chat_openai_stream<F>(
    cfg: &OpenAiCompatConfig,
    messages: &[ChatMessage],
    mut on_chunk: F,
) -> Result<String>
where
    F: FnMut(&str) + Send,
{
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let body = serde_json::json!({
        "model": cfg.model,
        "stream": true,
        "temperature": 0.4,
        "messages": messages,
    });

    let client = build_http_client(60)?;
    let mut req_builder = client.post(&url).json(&body);
    if !cfg.api_key.trim().is_empty() {
        req_builder = req_builder.bearer_auth(&cfg.api_key);
    }
    let resp = req_builder
        .send()
        .await
        .context("无法连接到 AI 接口，请检查网络或 Base URL")?;
    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        let snippet: String = err_body.chars().take(180).collect();
        anyhow::bail!("HTTP {status}: {snippet}");
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    let mut full = String::new();

    while let Some(item) = stream.next().await {
        let bytes = item?;
        buffer.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim().to_string();
            buffer.drain(..=pos);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim();
                if data == "[DONE]" || data.is_empty() {
                    continue;
                }
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(data) {
                    if let Some(delta) = v["choices"][0]["delta"]["content"].as_str() {
                        full.push_str(delta);
                        on_chunk(delta);
                    }
                }
            }
        }
    }

    Ok(full)
}

/// Batch translate all text blocks from a screenshot in one context-aware request
/// for Original Image Translation (MVP core feature).
pub async fn translate_blocks_batch(
    cfg: &OpenAiCompatConfig,
    blocks: &[BatchBlockInput],
    target_lang: &str,
) -> Result<Vec<BatchBlockOutput>> {
    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    let combined_text: String = blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join(" ");
    let effective_target = resolve_effective_target_lang(&combined_text, target_lang);
    let url = format!(
        "{}/chat/completions",
        cfg.base_url.trim_end_matches('/')
    );
    let payload_json = serde_json::to_string(blocks)?;
    let system_prompt = format!(
        "You translate UI/document screenshot text blocks into {} while keeping full-image context consistent. \
         Return ONLY a valid JSON array of objects with exact keys \"id\" and \"translated\", preserving every input id.",
        effective_target
    );

    let body = serde_json::json!({
        "model": cfg.model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": payload_json }
        ]
    });

    let client = build_http_client(45)?;
    let mut req_builder = client.post(&url).json(&body);
    if !cfg.api_key.trim().is_empty() {
        req_builder = req_builder.bearer_auth(&cfg.api_key);
    }
    let raw_resp = req_builder
        .send()
        .await
        .context("无法连接到批量翻译接口，请检查网络或 Base URL")?;
    let status = raw_resp.status();
    if !status.is_success() {
        let err_body = raw_resp.text().await.unwrap_or_default();
        let snippet: String = err_body.chars().take(180).collect();
        anyhow::bail!("HTTP {status}: {snippet}");
    }
    let resp: serde_json::Value = raw_resp
        .json()
        .await
        .context("批量翻译响应不是合法 JSON")?;

    let content = resp["choices"][0]["message"]["content"]
        .as_str()
        .context("empty completion content")?;
    let cleaned = extract_json_array(content);
    let parsed: Vec<BatchBlockOutput> =
        serde_json::from_str(cleaned).context("failed to parse batch translation JSON array")?;
    Ok(parsed)
}

fn extract_json_array(raw: &str) -> &str {
    let s = raw.trim();
    if let (Some(start), Some(end)) = (s.find('['), s.rfind(']')) {
        if end >= start {
            return &s[start..=end];
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_camel_and_snake_case() {
        assert_eq!(preprocess_identifier("capturePrimaryMonitor"), "capture Primary Monitor");
        assert_eq!(preprocess_identifier("image_translate_mode"), "image translate mode");
        assert_eq!(preprocess_identifier("Hello world sentence"), "Hello world sentence");
    }

    #[test]
    fn extracts_fenced_json_array() {
        let raw = "```json\n[{\"id\":\"1\",\"translated\":\"你好\"}]\n```";
        assert_eq!(extract_json_array(raw), "[{\"id\":\"1\",\"translated\":\"你好\"}]");
    }

    #[test]
    fn resolves_smart_bidirectional_zh_en() {
        assert_eq!(resolve_effective_target_lang("Hello world", "auto"), "zh-CN");
        assert_eq!(resolve_effective_target_lang("你好世界", "auto"), "en");
        assert_eq!(resolve_effective_target_lang("React 组件状态管理", "auto"), "en");
        assert_eq!(resolve_effective_target_lang("こんにちは世界", "auto"), "zh-CN");
        assert_eq!(resolve_effective_target_lang("你好世界", "ja"), "ja");
    }
}
