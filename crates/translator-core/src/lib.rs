use anyhow::{Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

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

    let url = format!(
        "{}/chat/completions",
        cfg.base_url.trim_end_matches('/')
    );
    let system_prompt = format!(
        "You are a concise, accurate translator. Translate the user text from {} to {}. Output only the translated result without explanations.",
        req.source_lang, req.target_lang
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

    let client = reqwest::Client::new();
    let resp = client
        .post(&url)
        .bearer_auth(&cfg.api_key)
        .json(&body)
        .send()
        .await
        .context("failed to send translation request")?
        .error_for_status()
        .context("translation provider returned error status")?;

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

    let url = format!(
        "{}/chat/completions",
        cfg.base_url.trim_end_matches('/')
    );
    let payload_json = serde_json::to_string(blocks)?;
    let system_prompt = format!(
        "You translate UI/document screenshot text blocks into {} while keeping full-image context consistent. \
         Return ONLY a valid JSON array of objects with exact keys \"id\" and \"translated\", preserving every input id.",
        target_lang
    );

    let body = serde_json::json!({
        "model": cfg.model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": payload_json }
        ]
    });

    let client = reqwest::Client::new();
    let resp: serde_json::Value = client
        .post(&url)
        .bearer_auth(&cfg.api_key)
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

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
}
