use crate::catalog::key;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SelectionMemory {
    #[serde(default)]
    pub paths: HashMap<PathBuf, String>,
    #[serde(default)]
    pub names: HashMap<String, String>,
}

impl SelectionMemory {
    pub fn load(data_dir: &Path) -> Self {
        fs::read(data_dir.join("selection-memory.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn remember(&mut self, data_dir: &Path, folder: &Path, folder_name: &str, icon_name: &str) {
        self.paths
            .insert(folder.to_path_buf(), icon_name.to_string());
        self.names.insert(key(folder_name), icon_name.to_string());
        let _ = self.save(data_dir);
    }

    pub fn icon_for(&self, folder: &Path, folder_name: &str) -> Option<&str> {
        self.paths
            .get(folder)
            .or_else(|| self.names.get(&key(folder_name)))
            .map(String::as_str)
    }

    fn save(&self, data_dir: &Path) -> Result<()> {
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join("selection-memory.json");
        let temporary = data_dir.join("selection-memory.json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(temporary, path).context("无法保存图标选择记忆")
    }
}
