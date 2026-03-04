use anyhow::{bail, Context, Result};
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::sampling::LlamaSampler;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::collections::HashMap;
use crate::registry::Model;
use sysinfo::System;
use log::info;
use tokio::sync::mpsc;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum RuntimeProfile {
    Fast,
    Balanced,
    Creative,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct GenerationConfig {
    pub n_predict: i32,
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: i32,
    pub repeat_penalty: f32,
    pub stop_sequences: Vec<String>,
    pub n_ctx: Option<u32>,
    pub n_threads: Option<u32>,
    pub n_gpu_layers: Option<u32>,
    pub flash_attention: bool,
    pub rope_scaling: Option<f32>,
    pub user_profile: Option<RuntimeProfile>,
}

impl Default for GenerationConfig {
    fn default() -> Self {
        Self {
            n_predict: 256,
            temperature: 0.7,
            top_p: 0.9,
            top_k: 40,
            repeat_penalty: 1.1,
            stop_sequences: Vec::new(),
            n_ctx: Some(2048),
            n_threads: Some(4),
            n_gpu_layers: None,
            flash_attention: true,
            rope_scaling: None,
            user_profile: Some(RuntimeProfile::Balanced),
        }
    }
}

impl GenerationConfig {
    pub fn apply_profile(&mut self) {
        if let Some(profile) = &self.user_profile {
            match profile {
                RuntimeProfile::Fast => {
                    self.temperature = 0.2;
                    self.top_p = 0.5;
                }
                RuntimeProfile::Balanced => {
                    self.temperature = 0.7;
                    self.top_p = 0.9;
                }
                RuntimeProfile::Creative => {
                    self.temperature = 1.0;
                    self.top_p = 1.0;
                }
            }
        }
    }
}

pub struct LoadedModel {
    pub info: Model,
    pub model: LlamaModel,
    pub context: Mutex<llama_cpp_2::context::LlamaContext<'static>>,
    pub added_at: chrono::DateTime<chrono::Utc>,
}

unsafe impl Send for LoadedModel {}
unsafe impl Sync for LoadedModel {}

#[derive(Clone)]
pub struct RuntimeManager {
    loaded_models: Arc<Mutex<HashMap<i64, Arc<LoadedModel>>>>,
    backend: Arc<LlamaBackend>,
}

impl RuntimeManager {
    pub fn new() -> Result<Self> {
        let backend = LlamaBackend::init()?;
        Ok(Self {
            loaded_models: Arc::new(Mutex::new(HashMap::new())),
            backend: Arc::new(backend),
        })
    }

    pub fn backend(&self) -> Arc<LlamaBackend> {
        self.backend.clone()
    }

    fn safe_lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        match mutex.lock() {
            Ok(guard) => guard,
            Err(e) => e.into_inner(),
        }
    }

    pub fn load_model(&self, model_info: Model) -> Result<()> {
        {
            let loaded = Self::safe_lock(&self.loaded_models);
            if loaded.contains_key(&model_info.id) {
                return Ok(());
            }
        }
        
        // Enforce single model mode, free previous VRAM and context
        self.unload_all();

        let mut sys = System::new_all();
        sys.refresh_all();
        let free_mem = sys.available_memory();
        let cpu_cores = sys.physical_core_count().unwrap_or(4);
        
        let context_limit = model_info.context_size.unwrap_or(2048) as u64;
        let kv_cache_estimate = context_limit * 1024 * 1024 / 2048;
        let total_required = (model_info.size as u64) + kv_cache_estimate + (1024 * 1024 * 64);

        if free_mem < total_required {
             bail!("⚠️ Insufficient RAM to run this AI model. Available: {} MB, Required: {} MB. Try a 'Small' model.", 
                free_mem / 1024 / 1024, total_required / 1024 / 1024);
        }

        let mut model_params = LlamaModelParams::default();
        
        if let Some(n_gpu_layers) = model_info.n_gpu_layers {
             if n_gpu_layers > 0 {
                info!("Using {} GPU layers as requested.", n_gpu_layers);
                model_params = model_params.with_n_gpu_layers(n_gpu_layers);
             }
        } else {
             info!("Auto-detecting hardware profile... (CPU: {} cores)", cpu_cores);
             model_params = model_params.with_n_gpu_layers(1024); // Optimize for max layers instead of CPU by default when None
        }
        
        let path = PathBuf::from(&model_info.path);
        let model = LlamaModel::load_from_file(&self.backend, &path, &model_params)
            .map_err(|e| anyhow::anyhow!("AI Loading failed: Please check if the file exists at {:?}. Details: {:?}", path, e))?;

        let n_ctx_worker = model_info.context_size.unwrap_or(4096);
        let ctx_params = llama_cpp_2::context::params::LlamaContextParams::default()
            .with_n_ctx(Some(std::num::NonZeroU32::new(n_ctx_worker as u32).unwrap()))
            .with_n_threads(num_cpus::get() as i32);
        
        let ctx = model.new_context(&self.backend, ctx_params)
            .context("Failed to create unified worker context")?;
        
        let static_ctx: llama_cpp_2::context::LlamaContext<'static> = unsafe { 
            std::mem::transmute(ctx)
        };

        let wrapped_model = Arc::new(LoadedModel {
            info: model_info.clone(),
            model,
            context: Mutex::new(static_ctx),
            added_at: chrono::Utc::now(),
        });
        
        let mut loaded = Self::safe_lock(&self.loaded_models);
        loaded.insert(model_info.id, wrapped_model);

        info!("✅ AI ready.");
        Ok(())
    }

    pub fn is_loaded(&self, id: i64) -> bool {
        let loaded = Self::safe_lock(&self.loaded_models);
        loaded.contains_key(&id)
    }

    pub fn unload_model(&self, id: i64) {
        let mut loaded = Self::safe_lock(&self.loaded_models);
        if let Some(wrapped) = loaded.remove(&id) {
            let mut ctx_lock = Self::safe_lock(&wrapped.context);
            // Explicitly clear KV cache
            let _ = ctx_lock.clear_kv_cache_seq(None, None, None);
        }
    }

    pub fn unload_all(&self) {
        let mut loaded = Self::safe_lock(&self.loaded_models);
        let ids: Vec<i64> = loaded.keys().cloned().collect();
        for id in ids {
            if let Some(wrapped) = loaded.remove(&id) {
                let mut ctx_lock = Self::safe_lock(&wrapped.context);
                let _ = ctx_lock.clear_kv_cache_seq(None, None, None);
            }
        }
    }

    pub fn list_loaded(&self) -> Vec<Model> {
        let loaded = Self::safe_lock(&self.loaded_models);
        loaded.values().map(|m| m.info.clone()).collect()
    }

    pub fn generate_sync(
        &self, 
        id: i64, 
        prompt: &str, 
        mut config: GenerationConfig, 
        tx: mpsc::Sender<Result<String, String>>
    ) -> Result<()> {
        let model_arc = {
            let loaded = Self::safe_lock(&self.loaded_models);
            loaded.get(&id).cloned().context("Model not loaded")?
        };

        config.apply_profile();

        let mut ctx_lock = Self::safe_lock(&model_arc.context);
        
        let tokens_list = model_arc.model.str_to_token(prompt, llama_cpp_2::model::AddBos::Always)?;
        
        let mut sampler = LlamaSampler::chain_simple(vec![
            llama_cpp_2::sampling::LlamaSampler::temp(config.temperature),
            llama_cpp_2::sampling::LlamaSampler::top_p(config.top_p, 1),
            llama_cpp_2::sampling::LlamaSampler::greedy(),
        ]);
        
        let mut n_past = 0_i32;
        let mut decoder = encoding_rs::UTF_8.new_decoder();

        // Process prompt
        let mut batch = LlamaBatch::new(2048, 1);
        for (i, &t) in tokens_list.iter().enumerate() {
            let is_last = i == tokens_list.len() - 1;
            batch.add(t, n_past, &[0], is_last).unwrap();
            n_past += 1;
        }

        if let Err(e) = ctx_lock.decode(&mut batch) {
            let _ = tx.blocking_send(Err(format!("Batch decode error: {}", e)));
            return Ok(());
        }

        let mut current_token = sampler.sample(&ctx_lock, batch.n_tokens() - 1);
        sampler.accept(current_token);
        
        let n_ctx = config.n_ctx.unwrap_or(2048) as i32;

        let mut generated = 0;
        while !model_arc.model.is_eog_token(current_token) && generated < config.n_predict && n_past < n_ctx - 1 {
            let text = model_arc.model.token_to_piece(current_token, &mut decoder, true, None).unwrap_or_default();
            
            if let Err(_) = tx.blocking_send(Ok(text)) {
                break; // receiver dropped
            }

            batch.clear();
            batch.add(current_token, n_past, &[0], true).unwrap();
            n_past += 1;
            
            if let Err(e) = ctx_lock.decode(&mut batch) {
                let _ = tx.blocking_send(Err(format!("Decode error: {}", e)));
                break;
            }

            current_token = sampler.sample(&ctx_lock, 0);
            sampler.accept(current_token);
            generated += 1;
        }
        
        ctx_lock.clear_kv_cache_seq(None, None, None).unwrap_or_default();

        Ok(())
    }
}
