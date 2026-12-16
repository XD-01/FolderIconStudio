use crate::lang::Language;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppTheme {
    #[default]
    Graphite,
    Dark,
    Light,
}

impl AppTheme {
    pub fn toggle(self) -> Self {
        match self {
            Self::Graphite | Self::Dark => Self::Light,
            Self::Light => Self::Graphite,
        }
    }

    pub fn label(self, language: Language) -> &'static str {
        match (self, language) {
            (Self::Graphite | Self::Dark, Language::Zh) => "浅色界面",
            (Self::Graphite | Self::Dark, Language::En) => "Light theme",
            (Self::Light, Language::Zh) => "深色界面",
            (Self::Light, Language::En) => "Dark theme",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    #[serde(default)]
    pub theme: AppTheme,
    #[serde(default)]
    pub language: Language,
}

pub fn load(data_dir: &Path) -> Settings {
    fs::read(data_dir.join("settings.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, settings: &Settings) -> Result<()> {
    fs::create_dir_all(data_dir)?;
    let path: PathBuf = data_dir.join("settings.json");
    let temporary = data_dir.join("settings.json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(settings)?)?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&temporary, path).context("无法保存界面设置")
}
