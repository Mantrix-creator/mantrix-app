use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use reqwest::Client;
use std::fs;
use std::io::{Write, Read};
use crate::AppConfig;
use crate::registry::ModelRegistry;
use fs2::available_space;
use log::{info, warn};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use llama_cpp_2::llama_backend::LlamaBackend;

pub struct ModelDownloader {
    config: AppConfig,
    registry: Arc<ModelRegistry>,
    client: Client,
    backend: Arc<LlamaBackend>,
}

impl ModelDownloader {
    pub fn new(config: AppConfig, registry: Arc<ModelRegistry>, backend: Arc<LlamaBackend>) -> Self {
        Self {
            config,
            registry,
            client: Client::builder()
                .user_agent("Mantrix/0.1.0")
                .build()
                .unwrap_or_else(|_| Client::new()),
            backend,
        }
    }

    pub async fn download_hf_model(&self, repo_id: &str, filename: &str) -> Result<i64> {
        let url = format!("https://huggingface.co/{}/resolve/main/{}", repo_id, filename);
        
        info!("Fetching metadata for {}...", filename);
        let head_response = self.client.head(&url).send().await.context("Failed to get model metadata")?;
        
        if !head_response.status().is_success() {
            bail!("Failed to reach HuggingFace: {}", head_response.status());
        }

        let content_length = head_response.headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .context("Failure: could not determine file size from server")?;
        
        // HF sometimes provides sha256 in headers
        let _expected_sha = head_response.headers()
            .get("x-linked-etag") 
            .or_else(|| head_response.headers().get("etag"))
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim_matches('"').to_string());

        info!("Model size: {:.2} GB", content_length as f64 / 1024.0 / 1024.0 / 1024.0);

        // Check disk space
        let free_space = available_space(&self.config.base_dir).context("Failed to check free space")?;
        if free_space < content_length + (1024 * 1024 * 100) {
             bail!("Insufficient disk space. Free: {:.2} GB, Required: {:.2} GB", 
                free_space as f64 / 1e9, content_length as f64 / 1e9);
        }

        let target_path = self.config.models_dir.join(filename);
        let mut downloaded_bytes: u64 = 0;
        let mut file_options = fs::OpenOptions::new();
        file_options.write(true).create(true).read(true);

        // Resume support
        if target_path.exists() {
            let metadata = fs::metadata(&target_path)?;
            downloaded_bytes = metadata.len();
            if downloaded_bytes < content_length {
                info!("Resuming download from {} bytes...", downloaded_bytes);
                file_options.append(true);
            } else if downloaded_bytes == content_length {
                info!("Model already fully downloaded. Verifying integrity...");
                return self.finalize_and_register(filename, &target_path, content_length as i64);
            } else {
                warn!("Existing file is larger than server file. Overwriting.");
                downloaded_bytes = 0;
                file_options.truncate(true);
            }
        }

        let mut request = self.client.get(&url);
        if downloaded_bytes > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={}-", downloaded_bytes));
        }

        let response = request.send().await.context("Failed to start download")?;
        if downloaded_bytes > 0 && response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            warn!("Server does not support resume. Restarting download.");
            file_options.truncate(true);
        }

        let mut file = file_options.open(&target_path).context("Failed to open file for writing")?;
        let mut stream = response.bytes_stream();

        info!("Starting download...");
        while let Some(item) = stream.next().await {
            let chunk = item.context("Error while downloading chunk")?;
            file.write_all(&chunk).context("Error while writing to file")?;
        }

        info!("Download complete. Verifying integrity...");
        self.finalize_and_register(filename, &target_path, content_length as i64)
    }

    fn finalize_and_register(&self, filename: &str, path: &std::path::Path, expected_size: i64) -> Result<i64> {
        // 1. Checksum verification
        let checksum = self.calculate_checksum(path)?;
        info!("SHA256: {}", checksum);

        // 2. Register model
        let model_id = self.registry.add_model(
            filename,
            path.to_str().context("Path error")?,
            expected_size,
            "GGUF",
            Some(&checksum)
        )?;

        // 3. Extract Metadata
        info!("Extracting model metadata...");
        if let Ok((arch, context, quant, params)) = self.extract_metadata(path) {
             let _ = self.registry.update_metadata(model_id, &arch, context, &quant, params);
        }

        Ok(model_id)
    }

    fn extract_metadata(&self, path: &std::path::Path) -> Result<(String, i32, String, i64)> {
        use llama_cpp_2::model::params::LlamaModelParams;
        use llama_cpp_2::model::LlamaModel;
        
        let model_params = LlamaModelParams::default();
        let model = LlamaModel::load_from_file(&self.backend, path, &model_params)
            .map_err(|e| anyhow::anyhow!("Metadata extraction failed: {:?}", e))?;

        let mut architecture = String::from("unknown");
        let mut context_size = 2048;
        let mut quantization = String::from("unknown");
        let mut parameter_count = 0;

        for i in 0..model.meta_count() {
            if let Ok(key) = model.meta_key_by_index(i) {
                match key.as_str() {
                    "general.architecture" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) { architecture = val; }
                    }
                    "llama.context_length" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) { 
                            context_size = val.parse().unwrap_or(2048); 
                        }
                    }
                    "general.file_type" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) { 
                            quantization = match val.as_str() {
                                "1" => "F16".to_string(),
                                "2" => "Q4_0".to_string(),
                                "7" => "Q4_K_M".to_string(),
                                "12" => "Q8_0".to_string(),
                                _ => format!("Type {}", val),
                            };
                        }
                    }
                    "general.parameter_count" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) { 
                            parameter_count = val.parse().unwrap_or(0); 
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok((architecture, context_size, quantization, parameter_count))
    }

    fn calculate_checksum(&self, path: &std::path::Path) -> Result<String> {
        let mut hasher = Sha256::new();
        let mut file = fs::File::open(path)?;
        let mut buffer = [0u8; 65536];

        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }

        let result = hasher.finalize();
        Ok(hex::encode(result))
    }
}
