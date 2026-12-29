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

fn map_edge_lang(code: &str) -> &str {
    match code.trim() {
        "zh-CN" | "zh" | "zh-Hans" => "zh-Hans",
        "zh-TW" | "zh-HK" | "zh-Hant" => "zh-Hant",
        "en" | "en-US" | "en-GB" => "en",
        "ja" | "jp" => "ja",
        "ko" | "kr" => "ko",
        "fr" => "fr",
        "de" => "de",
        other => other,
    }
}

async fn fetch_edge_translate_token(client: &reqwest::Client) -> Result<String> {
    let resp = client
        .get("https://edge.microsoft.com/translate/auth")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 Edg/130.0.0.0",
        )
        .send()
        .await
        .context("无法连接内置免费翻译服务")?;
    if !resp.status().is_success() {
        anyhow::bail!("免费翻译鉴权失败: HTTP {}", resp.status());
    }
    let token = resp.text().await?.trim().to_string();
    if token.is_empty() {
        anyhow::bail!("免费翻译服务返回空令牌");
    }
    Ok(token)
}

/// Zero-config free batch translation using Microsoft Edge Translator endpoint
/// (works directly in China & globally without API key).
pub async fn translate_blocks_free(
    blocks: &[BatchBlockInput],
    target_lang: &str,
) -> Result<Vec<BatchBlockOutput>> {
    if blocks.is_empty() {
        return Ok(Vec::new());
    }

    let client = build_http_client(20)?;
    let token = fetch_edge_translate_token(&client).await?;
    let to = map_edge_lang(target_lang);
    let url = format!(
        "https://api-edge.cognitive.microsofttranslator.com/translate?from=&to={to}&api-version=3.0&includeSentenceLength=false"
    );

    let payload: Vec<serde_json::Value> = blocks
        .iter()
        .map(|b| serde_json::json!({ "Text": b.text }))
        .collect();

    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .json(&payload)
        .send()
        .await
        .context("免费翻译请求失败")?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(160).collect();
        anyhow::bail!("免费翻译服务返回 HTTP {status}: {snippet}");
    }

    let arr: Vec<serde_json::Value> = resp
        .json()
        .await
        .context("免费翻译返回数据解析失败")?;

    let mut out = Vec::with_capacity(blocks.len());
    for (idx, blk) in blocks.iter().enumerate() {
        let translated = arr
            .get(idx)
            .and_then(|item| item["translations"][0]["text"].as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| blk.text.clone());
        out.push(BatchBlockOutput {
            id: blk.id.clone(),
            translated,
        });
    }
    Ok(out)
}

/// Zero-config free single-text translation using Microsoft Edge Translator endpoint.
pub async fn translate_text_free(text: &str, target_lang: &str, split_identifier: bool) -> Result<String> {
    let prepared = if split_identifier {
        preprocess_identifier(text)
    } else {
        text.to_string()
    };
    let blocks = vec![BatchBlockInput {
        id: "0".into(),
        text: prepared,
    }];
    let mut results = translate_blocks_free(&blocks, target_lang).await?;
    Ok(results
        .pop()
        .map(|r| r.translated)
        .unwrap_or_default())
}

/// Verify that the configured OpenAI-compatible endpoint responds to a tiny translation request.
pub async fn test_openai_connection(cfg: &OpenAiCompatConfig, target_lang: &str) -> Result<String> {
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let body = serde_json::json!({
        "model": cfg.model,
        "temperature": 0.0,
        "max_tokens": 32,
        "messages": [
            {
                "role": "system",
                "content": format!("Translate the user text into {}. Output only the translation.", target_lang)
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
}
