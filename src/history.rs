use crate::tone::Tone;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub folder: PathBuf,
    pub folder_name: String,
    pub icon_name: String,
    pub icon_file: String,
    #[serde(default)]
    pub tone: Option<Tone>,
    pub applied_at: u64,
    pub original_folder_attributes: u32,
    pub original_ini_attributes: Option<u32>,
    pub original_ini_backup: Option<PathBuf>,
    pub managed_icon_backup: Option<PathBuf>,
}

pub fn history_path(data_dir: &Path) -> PathBuf {
    data_dir.join("history.json")
}

pub fn load(data_dir: &Path) -> Vec<HistoryEntry> {
    let path = history_path(data_dir);
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save(data_dir: &Path, entries: &[HistoryEntry]) -> Result<()> {
    fs::create_dir_all(data_dir)?;
    let path = history_path(data_dir);
    let temp = data_dir.join("history.json.tmp");
    let bytes = serde_json::to_vec_pretty(entries)?;
    fs::write(&temp, bytes)?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&temp, path).context("无法保存恢复记录")
}

pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn new_backup_dir(data_dir: &Path, folder: &Path) -> Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let safe_name = folder
        .file_name()
        .map(|s| s.to_string_lossy())
        .unwrap_or_else(|| "folder".into());
    let safe_name: String = safe_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let dir = data_dir
        .join("backups")
        .join(format!("{nanos}_{safe_name}"));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
