use anyhow::{Context, Result};
use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ExperienceLevel {
    Simple,
    Advanced,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum UpdateChannel {
    Stable,
    Beta,
    Nightly,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct AppConfig {
    pub base_dir: PathBuf,
    pub models_dir: PathBuf,
    pub database_path: PathBuf,
    pub local_only: bool,
    pub experience_level: ExperienceLevel,
    pub update_channel: UpdateChannel,
    pub auto_start: bool,
    pub theme: String, // "system", "light", "dark"
}

impl AppConfig {
    pub fn load() -> Result<Self> {
        let user_dirs = UserDirs::new().context("Could not determine user directories")?;
        let home_dir = user_dirs.home_dir().to_path_buf();
        let base_dir = home_dir.join(".mantrix");
        let models_dir = base_dir.join("models");
        let database_path = base_dir.join("mantrix.db");
        let config_file = base_dir.join("config.json");

        let mut config = if config_file.exists() {
            let content = fs::read_to_string(&config_file)?;
            serde_json::from_str(&content).unwrap_or_else(|_| Self::default_at(&base_dir))
        } else {
            Self::default_at(&base_dir)
        };

        // Always ensure paths are correct regardless of loaded config's paths
        config.base_dir = base_dir;
        config.models_dir = models_dir;
        config.database_path = database_path;

        config.ensure_dirs()?;
        Ok(config)
    }

    fn default_at(base_dir: &PathBuf) -> Self {
        Self {
            base_dir: base_dir.clone(),
            models_dir: base_dir.join("models"),
            database_path: base_dir.join("mantrix.db"),
            local_only: true,
            experience_level: ExperienceLevel::Simple,
            update_channel: UpdateChannel::Stable,
            auto_start: false,
            theme: "system".to_string(),
        }
    }

    pub fn save(&self) -> Result<()> {
        let config_file = self.base_dir.join("config.json");
        let content = serde_json::to_string_pretty(self)?;
        fs::write(config_file, content)?;
        Ok(())
    }

    fn ensure_dirs(&self) -> Result<()> {
        if !self.base_dir.exists() {
            fs::create_dir_all(&self.base_dir)
                .with_context(|| format!("Failed to create base directory: {:?}", self.base_dir))?;
        }
        if !self.models_dir.exists() {
            fs::create_dir_all(&self.models_dir)
                .with_context(|| format!("Failed to create models directory: {:?}", self.models_dir))?;
        }
        Ok(())
    }
}
