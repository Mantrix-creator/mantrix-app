use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use crate::AppConfig;
use crate::registry::ModelRegistry;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use log::info;

pub struct ModelImporter {
    config: AppConfig,
    registry: Arc<ModelRegistry>,
    backend: Arc<LlamaBackend>,
}

impl ModelImporter {
    pub fn new(config: AppConfig, registry: Arc<ModelRegistry>, backend: Arc<LlamaBackend>) -> Self {
        Self { config, registry, backend }
    }

    pub fn import_gguf(&self, source_path: &Path) -> Result<i64> {
        // 1. Validate file exists
        if !source_path.exists() {
            bail!("Source file does not exist: {:?}", source_path);
        }

        // 2. Validate .gguf extension
        if source_path.extension().and_then(|ext| ext.to_str()) != Some("gguf") {
            bail!("Only .gguf files are supported: {:?}", source_path);
        }

        // 3. Validate magic bytes (GGUF: 'G' 'G' 'U' 'F')
        let mut file = fs::File::open(source_path)?;
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic).context("Failed to read magic bytes")?;
        if &magic != b"GGUF" {
            bail!("File is not a valid GGUF file (invalid magic bytes)");
        }

        // 4. Calculate checksum
        info!("Calculating checksum for {:?}...", source_path);
        let checksum = self.calculate_checksum(source_path)?;
        
        // 5. Get file metadata
        let fs_metadata = fs::metadata(source_path)?;
        let size = fs_metadata.len() as i64;
        let filename = source_path.file_name()
            .context("Invalid filename")?
            .to_str()
            .context("Filename is not valid UTF-8")?;

        // 6. Move to ~/.mantrix/models/
        let target_path = self.config.models_dir.join(filename);
        if target_path.exists() {
             bail!("Model already exists in models directory: {:?}", target_path);
        }
        
        info!("Copying model to {:?}...", target_path);
        fs::copy(source_path, &target_path).context("Failed to copy model to models directory")?;

        // 7. Extract GGUF Metadata
        info!("Extracting model metadata...");
        let (arch, context, quant, params_count) = self.extract_metadata(&target_path)?;

        // 8. Insert into registry
        info!("Registering model in database...");
        let model_id = self.registry.add_model(
            filename,
            target_path.to_str().context("Target path is not valid UTF-8")?,
            size,
            "GGUF",
            Some(&checksum),
        )?;

        // 9. Update metadata columns
        self.registry.update_metadata(model_id, &arch, context, &quant, params_count)?;

        Ok(model_id)
    }

    fn extract_metadata(&self, path: &Path) -> Result<(String, i32, String, i64)> {
        let model_params = LlamaModelParams::default();
        let model = LlamaModel::load_from_file(&self.backend, path, &model_params)
            .map_err(|e| anyhow::anyhow!("Failed to load model for metadata extraction: {:?}", e))?;

        let mut architecture = String::from("unknown");
        let mut context_size = 2048; // Default
        let mut quantization = String::from("unknown");
        let mut parameter_count = 0;

        let meta_count = model.meta_count();
        for i in 0..meta_count {
            if let Ok(key) = model.meta_key_by_index(i) {
                match key.as_str() {
                    "general.architecture" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) {
                             architecture = val;
                        }
                    }
                    "llama.context_length" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) {
                             context_size = val.parse().unwrap_or(2048);
                        }
                    }
                    "general.file_type" => {
                        if let Ok(val) = model.meta_val_str_by_index(i) {
                             quantization = self.map_file_type(&val);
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

    fn map_file_type(&self, file_type: &str) -> String {
        match file_type {
            "1" => "F16".to_string(),
            "2" => "Q4_0".to_string(),
            "3" => "Q4_1".to_string(),
            "8" => "Q5_0".to_string(),
            "9" => "Q5_1".to_string(),
            "12" => "Q8_0".to_string(),
            "7" => "Q4_K_M".to_string(),
            _ => format!("Type {}", file_type),
        }
    }

    fn calculate_checksum(&self, path: &Path) -> Result<String> {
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
