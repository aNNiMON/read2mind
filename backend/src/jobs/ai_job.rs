use std::time::Duration;

use reqwest::Client;
use serde_json::json;

use crate::config::AiConfig;
use crate::model::ai_features::AiFeature;
use crate::model::attachment::{MINDMAP_FILE_NAME, SUMMARY_FILE_NAME};

pub type AiResponse = Option<String>;

pub const IN_PROGRESS: &str = "in_progress";
pub const SKIPPED: &str = "skipped";
pub const COMPLETED: &str = "completed";

/// Summarize given content
pub async fn summarize(
    client: &Client,
    config: &AiConfig,
    content: &str,
) -> Result<AiResponse, String> {
    if let (Some(prompt), Some(model)) = (&config.summarize_prompt, &config.summarize_model) {
        let prompt = prompt.replace("{content}", content);
        chat_completion(
            client,
            config,
            config.summarize_timeout_sec,
            model,
            &prompt,
            config.summarize_extra_params.as_ref(),
        )
        .await
        .map(Some)
    } else {
        Ok(None)
    }
}

/// Generate an AI mindmap from the given content
pub async fn mindmap(
    client: &Client,
    config: &AiConfig,
    content: &str,
) -> Result<AiResponse, String> {
    if let (Some(prompt), Some(model)) = (&config.mindmap_prompt, &config.mindmap_model) {
        let prompt = prompt.replace("{content}", content);
        chat_completion(
            client,
            config,
            config.mindmap_timeout_sec,
            model,
            &prompt,
            config.mindmap_extra_params.as_ref(),
        )
        .await
        .map(Some)
    } else {
        Ok(None)
    }
}

/// Generate a unique job ID for the given path and AI feature
pub fn job_id(path: &str, feature: AiFeature) -> String {
    format!("{path}::{feature}")
}

/// Get the output filename for the given AI feature
pub fn output_filename(feature: AiFeature) -> &'static str {
    match feature {
        AiFeature::Summary => SUMMARY_FILE_NAME,
        AiFeature::Mindmap => MINDMAP_FILE_NAME,
    }
}

/// Call an OpenAI-compatible chat-completions endpoint
async fn chat_completion(
    client: &Client,
    config: &AiConfig,
    timeout_sec: u16,
    model: &str,
    prompt: &str,
    extra_params: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Result<String, String> {
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let body = build_chat_completion_body(model, prompt, extra_params);

    let mut req = client
        .post(&url)
        .timeout(Duration::from_secs(timeout_sec as u64))
        .json(&body);
    if let Ok(key) = std::env::var(&config.api_key_env)
        && !key.is_empty()
    {
        req = req.bearer_auth(key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("read body failed: {e}"))?;
    if !status.is_success() {
        return Err(format!("AI endpoint returned {status}: {text}"));
    }

    let parsed: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("parse response failed: {e}"))?;
    parsed["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.to_owned())
        .ok_or_else(|| format!("unexpected response: {text}"))
}

fn build_chat_completion_body(
    model: &str,
    prompt: &str,
    extra_params: Option<&serde_json::Map<String, serde_json::Value>>,
) -> serde_json::Value {
    let mut body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": prompt }],
    });
    if let (Some(obj), Some(extra)) = (body.as_object_mut(), extra_params) {
        for (key, value) in extra {
            if key != "model" && key != "messages" {
                obj.insert(key.clone(), value.clone());
            }
        }
    }
    body
}
