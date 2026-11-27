use std::{fs, path::Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::item::{ItemKind, ItemStatus};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub bind_address: String,
    #[serde(default)]
    pub api_secret: Option<String>,
    #[serde(default)]
    pub ai: Option<AiConfig>,
    #[serde(default)]
    pub saved_search: Vec<SavedSearch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedSearch {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ItemKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ItemStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConfig {
    pub base_url: String,
    pub api_key_env: String,
    #[serde(default)]
    pub summarize_prompt: Option<String>,
    #[serde(default)]
    pub summarize_model: Option<String>,
    #[serde(default = "default_timeout_sec")]
    pub summarize_timeout_sec: u16,
    #[serde(default)]
    pub summarize_extra_params: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default)]
    pub mindmap_prompt: Option<String>,
    #[serde(default)]
    pub mindmap_model: Option<String>,
    #[serde(default = "default_timeout_sec")]
    pub mindmap_timeout_sec: u16,
    #[serde(default)]
    pub mindmap_extra_params: Option<serde_json::Map<String, serde_json::Value>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bind_address: "127.0.0.1:8555".to_owned(),
            api_secret: None,
            ai: Some(Default::default()),
            saved_search: Vec::new(),
        }
    }
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".to_owned(),
            api_key_env: "OPENAI_API_KEY".to_owned(),
            summarize_prompt: Default::default(),
            summarize_model: Some("gpt-6-luna".to_owned()),
            summarize_extra_params: None,
            mindmap_prompt: Default::default(),
            mindmap_model: Some("gpt-6-luna".to_owned()),
            mindmap_extra_params: None,
            summarize_timeout_sec: default_timeout_sec(),
            mindmap_timeout_sec: default_timeout_sec(),
        }
    }
}

impl Config {
    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let config_path = Path::new("config.toml");
        if config_path.exists() {
            let content = fs::read_to_string(config_path)?;
            let mut config: Config = toml::from_str(&content)?;
            // Hash api_secret
            if let Some(api_secret) = &config.api_secret {
                let digest = Sha256::digest(api_secret.as_bytes());
                let hashed: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
                config.api_secret = Some(hashed);
            }
            if config.ai.is_none() {
                if let Ok(ai_config) = Self::load_ai_config() {
                    config.ai = Some(ai_config);
                }
            }
            Ok(config)
        } else {
            Ok(Self::default())
        }
    }

    fn load_ai_config() -> Result<AiConfig, Box<dyn std::error::Error>> {
        let config_path = Path::new("config.ai.toml");
        if config_path.exists() {
            let content = fs::read_to_string(config_path)?;
            let ai_config: AiConfig = toml::from_str(&content)?;
            Ok(ai_config)
        } else {
            Ok(Default::default())
        }
    }
}

fn default_timeout_sec() -> u16 {
    30
}
