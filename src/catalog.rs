use crate::tone::{self, Tone};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct IconRecord {
    pub name: String,
    pub file: PathBuf,
    pub category: String,
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub search: String,
    pub tone: Tone,
}

#[derive(Clone, Debug, Default)]
pub struct RuleWeights {
    pub folder_name: i32,
    pub marker_file: i32,
    pub dominant_extension: i32,
    pub manifest: i32,
}

#[derive(Clone, Debug)]
pub struct RecommendationRule {
    pub category: String,
    pub folder_aliases: Vec<String>,
    pub marker_files: Vec<String>,
    pub extensions: Vec<String>,
    pub manifest_paths: Vec<String>,
    pub recommended_tags: Vec<String>,
    pub weights: RuleWeights,
}

#[derive(Clone, Default)]
pub struct Catalog {
    pub icons: Vec<IconRecord>,
    pub by_name: HashMap<String, usize>,
    pub rules: Vec<RecommendationRule>,
}

#[derive(Deserialize)]
struct IndexFile {
    #[serde(default)]
    icons: Vec<IndexIcon>,
}

#[derive(Deserialize)]
struct IndexIcon {
    name: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    is_history: bool,
    #[serde(default)]
    url_icon: String,
}

#[derive(Deserialize)]
struct RulesFile {
    #[serde(default)]
    rules: Vec<RuleEntry>,
}

#[derive(Deserialize)]
struct RuleEntry {
    #[serde(default)]
    category: String,
    #[serde(default, rename = "folderAliases")]
    folder_aliases: Vec<String>,
    #[serde(default, rename = "markerFiles")]
    marker_files: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default, rename = "recommendedTags")]
    recommended_tags: Vec<String>,
    #[serde(default, rename = "manifestMatches")]
    manifest_matches: Vec<ManifestMatchEntry>,
    #[serde(default)]
    weights: WeightEntry,
}

#[derive(Deserialize)]
struct ManifestMatchEntry {
    #[serde(default)]
    file: String,
    #[serde(default, rename = "jsonPaths")]
    json_paths: Vec<String>,
}

#[derive(Deserialize, Default)]
struct WeightEntry {
    #[serde(default, rename = "folderName")]
    folder_name: i32,
    #[serde(default, rename = "markerFile")]
    marker_file: i32,
    #[serde(default, rename = "dominantExtension")]
    dominant_extension: i32,
    #[serde(default)]
    manifest: i32,
}

pub fn key(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn words(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut separator = false;
    for c in value.chars() {
        if c.is_alphanumeric() {
            if separator && !result.is_empty() {
                result.push(' ');
            }
            separator = false;
            for lower in c.to_lowercase() {
                result.push(lower);
            }
        } else {
            separator = true;
        }
    }
    result
}

impl Catalog {
    pub fn add_custom_icon(&mut self, name: String, file: PathBuf, tone: Tone) -> usize {
        let normalized = key(&name);
        if let Some(index) = self.by_name.get(&normalized) {
            return *index;
        }
        let index = self.icons.len();
        let search = name.replace(['_', '-'], " ").to_lowercase();
        self.by_name.insert(normalized, index);
        self.icons.push(IconRecord {
            name,
            file,
            category: "custom".into(),
            categories: vec!["custom".into()],
            tags: vec!["custom".into()],
            search,
            tone,
        });
        index
    }

    pub fn load_custom_icons(&mut self, data_dir: &Path, tones: &HashMap<String, String>) {
        let directory = data_dir.join("custom-icons");
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file()
                || !path
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|extension| {
                        extension.eq_ignore_ascii_case("ico")
                            || extension.eq_ignore_ascii_case("png")
                    })
            {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|value| value.to_str()) else {
                continue;
            };
            let tone = tone::resolve(&path, tones);
            self.add_custom_icon(stem.to_string(), path, tone);
        }
        self.icons
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.rebuild_name_index();
    }

    pub fn load(data_dir: &Path) -> Result<Self> {
        let library = data_dir.join("library");
        let index_path = library.join("Folder11.json");
        let mut catalog = Self::default();
        let mut seen = HashMap::new();
        let tones = tone::load_index();

        if let Ok(bytes) = fs::read(&index_path) {
            let index: IndexFile = serde_json::from_slice(&bytes).context("图标索引解析失败")?;
            for entry in index.icons {
                if entry.is_history || entry.name.trim().is_empty() {
                    continue;
                }
                let file_name = entry
                    .url_icon
                    .rsplit('/')
                    .next()
                    .filter(|name| name.to_ascii_lowercase().ends_with(".ico"))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{}.ico", entry.name));
                let file = library.join("ico").join(&file_name);
                if !file.is_file() {
                    continue;
                }
                let normalized = key(&entry.name);
                if normalized.is_empty() || seen.contains_key(&normalized) {
                    continue;
                }
                let mut categories = entry.categories;
                if !entry.category.is_empty() && !categories.contains(&entry.category) {
                    categories.push(entry.category.clone());
                }
                let mut search = String::new();
                search.push_str(&entry.name.replace(['_', '-'], " "));
                search.push(' ');
                search.push_str(&entry.category);
                search.push(' ');
                search.push_str(&categories.join(" "));
                search.push(' ');
                search.push_str(&entry.tags.join(" "));
                let tone = tone::resolve(&file, &tones);
                let index = catalog.icons.len();
                seen.insert(normalized.clone(), index);
                catalog.by_name.insert(normalized, index);
                catalog.icons.push(IconRecord {
                    name: entry.name,
                    file,
                    category: entry.category,
                    categories,
                    tags: entry.tags,
                    search: search.to_lowercase(),
                    tone,
                });
            }
        }

        let ico_dir = library.join("ico");
        if let Ok(entries) = fs::read_dir(&ico_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file()
                    || path
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(str::to_ascii_lowercase)
                        != Some("ico".into())
                {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let stem = stem.to_string();
                let normalized = key(&stem);
                if normalized.is_empty() || seen.contains_key(&normalized) {
                    continue;
                }
                let index = catalog.icons.len();
                seen.insert(normalized.clone(), index);
                catalog.by_name.insert(normalized, index);
                let search = stem.replace(['_', '-'], " ").to_lowercase();
                let tone = tone::resolve(&path, &tones);
                catalog.icons.push(IconRecord {
                    name: stem,
                    file: path,
                    category: String::new(),
                    categories: Vec::new(),
                    tags: Vec::new(),
                    search,
                    tone,
                });
            }
        }

        let rules_path = library.join("metadata").join("recommendation-rules.json");
        if let Ok(bytes) = fs::read(rules_path) {
            if let Ok(rules) = serde_json::from_slice::<RulesFile>(&bytes) {
                catalog.rules = rules
                    .rules
                    .into_iter()
                    .map(|rule| RecommendationRule {
                        category: rule.category,
                        folder_aliases: rule.folder_aliases,
                        marker_files: rule.marker_files,
                        extensions: rule.extensions,
                        recommended_tags: rule.recommended_tags,
                        manifest_paths: rule
                            .manifest_matches
                            .into_iter()
                            .filter(|entry| {
                                entry.file.is_empty()
                                    || entry.file.eq_ignore_ascii_case("package.json")
                            })
                            .flat_map(|entry| entry.json_paths)
                            .collect(),
                        weights: RuleWeights {
                            folder_name: rule.weights.folder_name,
                            marker_file: rule.weights.marker_file,
                            dominant_extension: rule.weights.dominant_extension,
                            manifest: rule.weights.manifest,
                        },
                    })
                    .collect();
            }
        }

        catalog
            .icons
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        catalog.rebuild_name_index();
        Ok(catalog)
    }

    fn rebuild_name_index(&mut self) {
        self.by_name.clear();
        for (i, icon) in self.icons.iter().enumerate() {
            self.by_name.entry(key(&icon.name)).or_insert(i);
        }
    }

    pub fn resolve(&self, name: &str) -> Option<usize> {
        if let Some(index) = self.by_name.get(&key(name)) {
            return Some(*index);
        }
        let normalized = key(name);
        let mut base = normalized.as_str();
        while base.chars().last().is_some_and(|c| c.is_ascii_digit()) {
            base = &base[..base.len() - 1];
        }
        base = base.trim_end_matches('-');
        self.by_name.get(base).copied()
    }

    pub fn is_ready(&self) -> bool {
        self.icons.len() >= 100
    }

    pub fn category_icons(&self, category: &str) -> impl Iterator<Item = (usize, &IconRecord)> {
        self.icons.iter().enumerate().filter(move |(_, icon)| {
            icon.category.eq_ignore_ascii_case(category)
                || icon
                    .categories
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(category))
        })
    }
}
