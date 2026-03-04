use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MarketplaceModel {
    pub name: String,
    pub description: Option<String>,
    pub repo_id: String,
    pub filename: String,
    pub quantization: String,
    pub size_gb: f32,
    pub tags: Vec<String>,
    pub sha256: Option<String>,
}

pub struct Marketplace {
    registry_url: String,
}

impl Marketplace {
    pub fn new() -> Self {
        Self {
            // Default curated list
            registry_url: "https://api.mantrix.ai/v1/marketplace/models".to_string(),
        }
    }

    pub async fn fetch_models(&self) -> Result<Vec<MarketplaceModel>> {
        let client = reqwest::Client::new();
        // In this demo environment, we'll return a hardcoded list if the URL is unreachable.
        match client.get(&self.registry_url).send().await {
            Ok(res) => res.json().await.map_err(|e| anyhow::anyhow!("JSON parse error: {}", e)),
            Err(_) => {
                // Fallback Curated Marketplace (One-Click)
                Ok(vec![
                    MarketplaceModel {
                        name: "Llama-3-8B-Instruct".to_string(),
                        description: Some("Meta's latest 8B model. Balanced performance.".to_string()),
                        repo_id: "QuantFactory/Meta-Llama-3-8B-Instruct-GGUF".to_string(),
                        filename: "Meta-Llama-3-8B-Instruct.Q4_K_M.gguf".to_string(),
                        quantization: "Q4_K_M".to_string(),
                        size_gb: 4.9,
                        tags: vec!["chat".to_string(), "general".to_string()],
                        sha256: None,
                    },
                    MarketplaceModel {
                        name: "Mistral-7B-v0.3".to_string(),
                        description: Some("Highly versatile 7B model.".to_string()),
                        repo_id: "QuantFactory/Mistral-7B-v0.3-GGUF".to_string(),
                        filename: "Mistral-7B-v0.3.Q4_K_M.gguf".to_string(),
                        quantization: "Q4_K_M".to_string(),
                        size_gb: 4.5,
                        tags: vec!["chat".to_string(), "coding".to_string()],
                        sha256: None,
                    },
                    MarketplaceModel {
                        name: "Phi-3-Mini-Instruct".to_string(),
                        description: Some("Powerful tiny model from Microsoft.".to_string()),
                        repo_id: "QuantFactory/Phi-3-mini-4k-instruct-GGUF".to_string(),
                        filename: "Phi-3-mini-4k-instruct.Q4_K_M.gguf".to_string(),
                        quantization: "Q4_K_M".to_string(),
                        size_gb: 2.3,
                        tags: vec!["chat".to_string(), "mobile".to_string()],
                        sha256: None,
                    },
                ])
            }
        }
    }
}
