use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Model {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub size: i64,
    pub format: String, // e.g., GGUF
    pub checksum: Option<String>,
    pub added_at: DateTime<Utc>,
    pub architecture: Option<String>,
    pub context_size: Option<i32>,
    pub quantization: Option<String>,
    pub parameter_count: Option<i64>,
    pub n_gpu_layers: Option<u32>,
}

pub struct ModelRegistry {
    conn: Mutex<Connection>,
}

impl ModelRegistry {
    pub fn new(db_path: &Path) -> Result<Self> {
        let conn = Connection::open(db_path)
            .with_context(|| format!("Failed to open database at {:?}", db_path))?;
        
        // Create table with expanded schema
        conn.execute(
            "CREATE TABLE IF NOT EXISTS models (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                size INTEGER NOT NULL,
                format TEXT NOT NULL,
                checksum TEXT,
                added_at DATETIME DEFAULT CURRENT_TIMESTAMP,
                architecture TEXT,
                context_size INTEGER,
                quantization TEXT,
                parameter_count INTEGER,
                n_gpu_layers INTEGER DEFAULT 0
            )",
            [],
        ).context("Failed to create models table")?;

        // Migration: check if columns exist and add if missing (simple 0.9.0 migration)
        let _ = conn.execute("ALTER TABLE models ADD COLUMN architecture TEXT", []);
        let _ = conn.execute("ALTER TABLE models ADD COLUMN context_size INTEGER", []);
        let _ = conn.execute("ALTER TABLE models ADD COLUMN quantization TEXT", []);
        let _ = conn.execute("ALTER TABLE models ADD COLUMN parameter_count INTEGER", []);
        let _ = conn.execute("ALTER TABLE models ADD COLUMN n_gpu_layers INTEGER", []);

        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn add_model(&self, name: &str, path: &str, size: i64, format: &str, checksum: Option<&str>) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO models (name, path, size, format, checksum) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, path, size, format, checksum],
        ).context("Failed to add model to registry")?;

        Ok(conn.last_insert_rowid())
    }

    pub fn update_metadata(&self, id: i64, arch: &str, context: i32, quant: &str, params_count: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE models SET architecture = ?1, context_size = ?2, quantization = ?3, parameter_count = ?4 WHERE id = ?5",
            params![arch, context, quant, params_count, id],
        ).context("Failed to update model metadata")?;
        Ok(())
    }

    pub fn update_gpu_layers(&self, id: i64, n_layers: u32) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE models SET n_gpu_layers = ?1 WHERE id = ?2",
            params![n_layers, id],
        ).context("Failed to update model GPU layers")?;
        Ok(())
    }

    pub fn list_models(&self) -> Result<Vec<Model>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, name, path, size, format, checksum, added_at, architecture, context_size, quantization, parameter_count, n_gpu_layers FROM models")
            .context("Failed to prepare list_models statement")?;
        
        let rows = stmt.query_map([], |row| {
            Ok(Model {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                size: row.get(3)?,
                format: row.get(4)?,
                checksum: row.get(5)?,
                added_at: row.get(6)?,
                architecture: row.get(7)?,
                context_size: row.get(8)?,
                quantization: row.get(9)?,
                parameter_count: row.get(10)?,
                n_gpu_layers: row.get(11)?,
            })
        }).context("Failed to query models")?;

        let mut models = Vec::new();
        for row in rows {
            models.push(row.context("Failed to map row to Model")?);
        }
        Ok(models)
    }

    pub fn get_model(&self, id: i64) -> Result<Option<Model>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, name, path, size, format, checksum, added_at, architecture, context_size, quantization, parameter_count, n_gpu_layers FROM models WHERE id = ?1")
            .context("Failed to prepare get_model statement")?;
        
        let mut rows = stmt.query_map(params![id], |row| {
            Ok(Model {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                size: row.get(3)?,
                format: row.get(4)?,
                checksum: row.get(5)?,
                added_at: row.get(6)?,
                architecture: row.get(7)?,
                context_size: row.get(8)?,
                quantization: row.get(9)?,
                parameter_count: row.get(10)?,
                n_gpu_layers: row.get(11)?,
            })
        }).context("Failed to query model")?;

        if let Some(row) = rows.next() {
            Ok(Some(row.context("Failed to map row to Model")?))
        } else {
            Ok(None)
        }
    }

    pub fn remove_model(&self, id: i64) -> Result<()> {
        let model = self.get_model(id)?.context("Model not found in registry")?;
        
        // 1. Delete from disk
        let path = Path::new(&model.path);
        if path.exists() {
            std::fs::remove_file(path)
                .with_context(|| format!("Failed to delete model file at {:?}", path))?;
        }

        // 2. Delete from database
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM models WHERE id = ?1", params![id])
            .context("Failed to remove model from registry")?;
        
        Ok(())
    }
}
