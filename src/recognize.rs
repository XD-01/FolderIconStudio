use crate::catalog::{Catalog, RecommendationRule, key, words};
use crate::matching::fuzzy_equal;
use crate::memory::SelectionMemory;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const MANAGED_ICON: &str = ".folder-icon-studio.ico";

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub name: String,
    pub selected: bool,
    pub icon: Option<usize>,
    pub score: i32,
    pub current_icon: Option<usize>,
    pub applied_icon_file: Option<PathBuf>,
    pub applied_tone: Option<crate::tone::Tone>,
    pub applied: bool,
}

#[derive(Default)]
struct ScoreBoard {
    scores: HashMap<usize, i32>,
    evidence: HashMap<usize, String>,
}

impl ScoreBoard {
    fn add(&mut self, icon: usize, points: i32, evidence: impl Into<String>) {
        if points <= 0 {
            return;
        }
        *self.scores.entry(icon).or_insert(0) += points;
        let text = evidence.into();
        let current = self.evidence.entry(icon).or_default();
        if !current.contains(&text) {
            if !current.is_empty() {
                current.push_str(" · ");
            }
            if current.chars().count() + text.chars().count() <= 72 {
                current.push_str(&text);
            }
        }
    }

    fn ranked(&self) -> Vec<(usize, i32)> {
        let mut ranked: Vec<_> = self
            .scores
            .iter()
            .map(|(index, score)| (*index, *score))
            .collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked
    }
}

#[derive(Debug)]
struct ScannedContent {
    files: Vec<PathBuf>,
    names: HashSet<String>,
    extensions: HashMap<String, usize>,
    extension_total: usize,
    package_json: Option<Value>,
}

pub fn scan_folder(
    folder: &Path,
    catalog: &Catalog,
    applied_icons: &HashMap<PathBuf, (String, Option<PathBuf>, Option<crate::tone::Tone>)>,
    memory: &SelectionMemory,
) -> Candidate {
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.display().to_string());
    let content = inspect_content(folder);
    let mut board = ScoreBoard::default();

    score_folder_name(&name, catalog, &mut board);
    score_executables(folder, &content.files, catalog, &mut board);
    score_rules(&name, &content, catalog, &mut board);
    score_fuzzy_name(&name, catalog, &mut board);
    if let Some(remembered) = memory
        .icon_for(folder, &name)
        .and_then(|name| catalog.resolve(name))
    {
        board.add(remembered, 260, "上次选择");
    }

    let ranked = board.ranked();
    let best = ranked.first().copied();
    let second_score = ranked.get(1).map(|(_, score)| *score).unwrap_or(0);
    let (mut icon, mut score) = best.map_or((None, 0), |(index, score)| (Some(index), score));
    let ambiguous = second_score > 0 && score - second_score < 8;
    let selected = icon.is_some() && score >= 64 && !ambiguous;
    let applied = applied_icons.contains_key(folder);
    let applied_icon_file = applied_icons
        .get(folder)
        .and_then(|(_, file, _)| file.clone());
    let applied_tone = applied_icons.get(folder).and_then(|(_, _, tone)| *tone);
    let managed_icon = applied_icons.get(folder).and_then(|(name, file, _)| {
        catalog.resolve(name).or_else(|| {
            file.as_deref()
                .and_then(|path| path.file_stem())
                .and_then(|stem| stem.to_str())
                .and_then(|stem| catalog.resolve(stem))
        })
    });
    let current_icon = managed_icon.or_else(|| read_current_icon(folder, catalog));
    if managed_icon.is_some() {
        if let Some(index) = managed_icon {
            board.add(index, 200, "当前图标");
        }
    }
    if applied {
        if let Some(index) = managed_icon {
            icon = Some(index);
            score = score.max(180);
        }
    }
    if icon.is_none() {
        icon = catalog
            .resolve("folder11")
            .or_else(|| catalog.resolve("apps"))
            .or_else(|| (!catalog.icons.is_empty()).then_some(0));
        score = 20;
    }

    Candidate {
        path: folder.to_path_buf(),
        name,
        selected,
        icon,
        score,
        current_icon,
        applied_icon_file,
        applied_tone,
        applied,
    }
}

fn score_folder_name(name: &str, catalog: &Catalog, board: &mut ScoreBoard) {
    let normalized = key(name);
    if normalized.is_empty() {
        return;
    }
    let manual_index = manual_alias(&normalized).and_then(|target| {
        catalog
            .resolve(target)
            .or_else(|| manual_fallback(&normalized).and_then(|fallback| catalog.resolve(fallback)))
    });
    if let Some(index) = manual_index {
        let points = if is_generic_folder_name(&normalized) {
            168
        } else {
            112
        };
        board.add(index, points, "名称");
    }
    if let Some(index) = catalog.resolve(name) {
        if Some(index) != manual_index {
            board.add(index, 96, "名称");
        }
    }

    let folder_words = words(name);
    if folder_words.chars().count() >= 3 {
        let mut contains_matches = Vec::new();
        for (index, icon) in catalog.icons.iter().enumerate() {
            let icon_words = words(&icon.name);
            if icon_words.chars().count() < 4 {
                continue;
            }
            let icon_key = key(&icon.name);
            if icon_key.len() < 4 || icon_key == normalized {
                continue;
            }
            if normalized.contains(&icon_key) {
                contains_matches.push((icon_key.len(), index));
            } else if icon_words.split_whitespace().count() >= 2 && folder_words == icon_words {
                board.add(index, 90, "名称");
            }
        }
        contains_matches.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((length, index)) = contains_matches.first() {
            let points = 76 + (*length as i32).min(16);
            board.add(*index, points, "名称包含应用");
        }
    }
}

fn score_fuzzy_name(name: &str, catalog: &Catalog, board: &mut ScoreBoard) {
    let normalized = key(name);
    if normalized.len() < 5 || is_generic_folder_name(&normalized) {
        return;
    }
    let mut best: Option<(usize, i32)> = None;
    for (index, icon) in catalog.icons.iter().enumerate() {
        let icon_key = key(&icon.name);
        if icon_key.len() < 5
            || icon_key == normalized
            || icon.name.contains('-') && icon.name.ends_with("-1")
        {
            continue;
        }
        if fuzzy_equal(&normalized, &icon_key) {
            let score = 92 + icon_key.len().min(8) as i32;
            if best.is_none_or(|(_, old)| score > old) {
                best = Some((index, score));
            }
        }
    }
    if let Some((index, score)) = best {
        board.add(index, score, "相似名称");
    }
}

fn score_executables(folder: &Path, files: &[PathBuf], catalog: &Catalog, board: &mut ScoreBoard) {
    let ignored: HashSet<&str> = [
        "launcher",
        "updater",
        "update",
        "setup",
        "install",
        "installer",
        "uninstall",
        "unins000",
        "unins001",
        "crashhandler",
        "crashreport",
        "crashreporter",
        "vcredist_x64",
        "vcredist_x86",
        "dxsetup",
        "dotnetfx",
        "unitycrashhandler64",
        "easyanticheat_setup",
        "battleye_setup",
        "start",
        "startup",
        "config",
        "settings",
        "helper",
        "service",
        "elevation_service",
    ]
    .into_iter()
    .collect();

    for path in files {
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(extension.as_str(), "exe" | "lnk") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let normalized = key(stem);
        if normalized.len() < 3 || ignored.contains(normalized.as_str()) {
            continue;
        }
        let direct = path.parent() == Some(folder);
        if let Some(index) = catalog.resolve(stem) {
            let points = match (extension.as_str(), direct) {
                ("exe", true) => 118,
                ("lnk", true) => 104,
                ("exe", false) => 52,
                _ => 44,
            };
            board.add(index, points, format!("{stem}.{extension}"));
        } else if direct {
            if let Some(target) = manual_alias(&normalized) {
                if let Some(index) = catalog.resolve(target).or_else(|| {
                    manual_fallback(&normalized).and_then(|fallback| catalog.resolve(fallback))
                }) {
                    board.add(index, 108, format!("{stem}.{extension}"));
                }
            }
        }
    }
}

fn score_rules(name: &str, content: &ScannedContent, catalog: &Catalog, board: &mut ScoreBoard) {
    let mut rule_best: HashMap<usize, (i32, String)> = HashMap::new();
    let normalized_name = key(name);
    let folder_words = words(name);
    for rule in &catalog.rules {
        let mut points = 0;
        let mut evidence = String::new();

        for alias in &rule.folder_aliases {
            let alias_key = key(alias);
            if alias_key.is_empty() {
                continue;
            }
            if normalized_name == alias_key {
                points += rule.weights.folder_name;
                evidence = "文件夹规则".into();
                break;
            }
            if alias_key.chars().count() >= 4
                && (normalized_name.contains(&alias_key)
                    || (alias.contains(' ') && folder_words.contains(&words(alias))))
            {
                points += (rule.weights.folder_name * 3) / 4;
                evidence = "文件夹规则".into();
                break;
            }
        }

        for pattern in &rule.marker_files {
            if let Some(found) = content
                .names
                .iter()
                .find(|file| wildcard_match(pattern, file))
            {
                points += rule.weights.marker_file;
                evidence = found.clone();
                break;
            }
        }

        if content.extension_total >= 3 {
            if let Some((extension, count)) = content
                .extensions
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| a.0.cmp(b.0)))
            {
                let dominant = *count as f32 / content.extension_total as f32;
                if *count >= 2 && dominant >= 0.55 {
                    if rule.extensions.iter().any(|candidate| {
                        candidate
                            .trim_start_matches('.')
                            .eq_ignore_ascii_case(extension)
                    }) {
                        points += rule.weights.dominant_extension;
                        if evidence.is_empty() {
                            evidence = format!("{extension} 文件");
                        }
                    }
                }
            }
        }

        if rule.weights.manifest > 0 {
            if let Some(package) = &content.package_json {
                if manifest_matches(rule, package) {
                    points += rule.weights.manifest;
                    evidence = "package.json".into();
                }
            }
        }

        if points <= 0 {
            continue;
        }
        let mut matches: Vec<(usize, bool)> = catalog
            .category_icons(&rule.category)
            .map(|(index, icon)| {
                let tag_match = rule.recommended_tags.iter().any(|tag| {
                    icon.tags.iter().any(|icon_tag| {
                        let icon_tag = key(icon_tag);
                        let tag = key(tag);
                        !icon_tag.is_empty()
                            && !tag.is_empty()
                            && (icon_tag.contains(&tag) || tag.contains(&icon_tag))
                    })
                });
                let exact_category = icon.category.eq_ignore_ascii_case(&rule.category);
                (index, tag_match || exact_category)
            })
            .collect();
        if !matches.iter().any(|(_, strong)| *strong) {
            matches.sort_by(|a, b| {
                let score = |index: usize| {
                    let icon = &catalog.icons[index];
                    rule.recommended_tags
                        .iter()
                        .map(|tag| icon.name.to_lowercase().contains(&tag.to_lowercase()) as i32)
                        .sum::<i32>()
                };
                score(b.0).cmp(&score(a.0))
            });
            matches.truncate(6);
        }
        for (index, strong) in matches {
            let award = if strong { points + 8 } else { points / 4 };
            rule_best
                .entry(index)
                .and_modify(|(score, old_evidence)| {
                    if award > *score {
                        *score = award;
                        *old_evidence = evidence.clone();
                    }
                })
                .or_insert((award, evidence.clone()));
        }
    }
    for (index, (points, evidence)) in rule_best {
        board.add(index, points, evidence);
    }
}

fn manifest_matches(rule: &RecommendationRule, package: &Value) -> bool {
    rule.manifest_paths.iter().any(|path| {
        let mut current = package;
        for part in path.split('.') {
            let unescaped = part.replace("\\@", "@");
            let Some(next) = current.get(&unescaped) else {
                current = &Value::Null;
                break;
            };
            current = next;
        }
        match current {
            Value::String(value) => !value.is_empty(),
            Value::Object(_) | Value::Array(_) | Value::Number(_) | Value::Bool(_) => true,
            _ => false,
        }
    })
}

fn inspect_content(folder: &Path) -> ScannedContent {
    let mut files = Vec::new();
    let mut names = HashSet::new();
    let mut extensions = HashMap::new();
    let mut extension_total = 0;
    let mut package_json = None;
    let skipped: HashSet<&str> = [
        "node_modules",
        ".git",
        ".svn",
        "target",
        "build",
        "dist",
        "vendor",
        "AppData",
        "Windows",
        "$Recycle.Bin",
    ]
    .into_iter()
    .collect();

    for entry in WalkDir::new(folder)
        .max_depth(2)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0
                || entry.file_type().is_file()
                || !entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| skipped.contains(name))
        })
        .filter_map(Result::ok)
        .take(1200)
    {
        if !entry.file_type().is_file() || entry.depth() == 0 {
            continue;
        }
        let depth = entry.depth();
        let path = entry.into_path();
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if file_name.eq_ignore_ascii_case("desktop.ini")
            || file_name.eq_ignore_ascii_case("FolderIconStudio.ico")
        {
            continue;
        }
        if files.len() < 700
            || matches!(
                path.extension()
                    .and_then(|s| s.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("exe" | "lnk")
            )
        {
            files.push(path.clone());
        }
        if depth == 1 {
            names.insert(file_name.to_string());
        }
        if depth == 1 {
            if let Some(extension) = path.extension().and_then(|s| s.to_str()) {
                let extension = extension.to_ascii_lowercase();
                if !matches!(extension.as_str(), "exe" | "lnk" | "dll" | "ini" | "ico") {
                    *extensions.entry(extension).or_insert(0) += 1;
                    extension_total += 1;
                }
            }
        }
        if package_json.is_none()
            && path.parent() == Some(folder)
            && file_name.eq_ignore_ascii_case("package.json")
        {
            if let Ok(bytes) = fs::read(&path) {
                if bytes.len() <= 256 * 1024 {
                    package_json = serde_json::from_slice(&bytes).ok();
                }
            }
        }
    }

    ScannedContent {
        files,
        names,
        extensions,
        extension_total,
        package_json,
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let (mut p, mut t) = (0, 0);
    let (mut star, mut match_index) = (None, 0);
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            match_index = t;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            match_index += 1;
            t = match_index;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

fn read_current_icon(folder: &Path, catalog: &Catalog) -> Option<usize> {
    let bytes = fs::read(folder.join("desktop.ini")).ok()?;
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    for line in text.lines() {
        let line = line.trim();
        let Some(value) = line
            .strip_prefix("IconResource=")
            .or_else(|| line.strip_prefix("IconFile="))
        else {
            continue;
        };
        let path = value.split(',').next().unwrap_or("").trim();
        if Path::new(path)
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(MANAGED_ICON))
        {
            return None;
        }
        let stem = Path::new(path).file_stem().and_then(|s| s.to_str())?;
        if let Some(index) = catalog.resolve(stem) {
            return Some(index);
        }
    }
    None
}

pub fn manual_alias(normalized: &str) -> Option<&'static str> {
    let target = match normalized {
        "微信" | "wechat" | "weixin" => "wechat",
        "qq" => "qq",
        "钉钉" | "dingtalk" => "dingtalk",
        "飞书" | "lark" | "feishu" => "lark",
        "腾讯会议" | "wemeet" => "tencent_wemeet",
        "网易云音乐" | "neteasemusic" | "cloudmusic" => "netease_cloud_music",
        "qq音乐" | "qqmusic" => "qq",
        "酷狗音乐" | "kugou" => "kugou_music",
        "哔哩哔哩" | "bilibili" | "b站" => "bilibili",
        "百度网盘" | "baidunetdisk" | "baiduwangpan" => "baidu_netdisk",
        "阿里云盘" | "aliyundrive" | "alipan" => "aliyun_drive",
        "夸克网盘" | "quark" => "quark_drive",
        "迅雷" | "thunder" | "xunlei" => "xunlei_drive",
        "游戏" | "游戏库" | "games" | "game" | "gaming" => "microsoft_games",
        "文档" | "文件" | "documents" | "docs" => "microsoft_word",
        "下载" | "下载内容" | "downloads" | "download" => "downloads",
        "图片" | "照片" | "相册" | "pictures" | "photos" | "images" => "pictures",
        "视频" | "影片" | "电影" | "videos" | "movies" | "movie" => "movie-2",
        "音乐" | "音频" | "music" | "audio" => "music",
        "工具" | "实用工具" | "tools" | "utilities" => "apps",
        "软件" | "应用" | "apps" | "applications" | "programs" => "apps",
        "备份" | "backup" | "backups" => "archive",
        "压缩包" | "归档" | "archives" | "archive" => "archive",
        "设计" | "素材" | "design" | "assets" => "design",
        "教育" | "学习" | "学校" | "education" | "study" => "education",
        "工作" | "办公" | "work" | "office" => "briefcase",
        "项目" | "代码" | "开发" | "projects" | "project" | "code" | "dev" => {
            "visual_studio_code"
        }
        "笔记" | "notes" => "microsoft_onenote",
        "书籍" | "图书" | "books" => "books",
        "字体" | "fonts" | "font" => "font",
        "快捷方式" | "shortcuts" => "shortcuts",
        "原神" | "genshin" | "genshinimpact" => "genshin_impact",
        "崩坏星穹铁道" | "星穹铁道" | "honkaistarrail" => "honkai_star_rail",
        "绝区零" | "zenlesszonezero" => "zenless_zone_zero",
        "鸣潮" | "wutheringwaves" => "wuthering_waves",
        "英雄联盟" | "leagueoflegends" | "lol" => "league_of_legends",
        "无畏契约" | "valorant" | "瓦罗兰特" => "valorant",
        "逃离塔科夫" | "escapefromtarkov" | "eft" => "escape_from_tarkov",
        "三角洲行动" | "deltaforce" => "delta_force",
        "黑神话悟空" | "blackmythwukong" => "black_myth_wukong",
        "蒸汽平台" | "steam" => "steam",
        "epic" | "epicgames" => "epic_game_store",
        "战网" | "battlenet" => "battle.net",
        "育碧" | "ubisoft" | "uplay" => "ubisoft_connect",
        "ea" | "electronicarts" => "electronic_arts",
        "腾讯游戏" | "wegame" => "wegame",
        "我的世界" | "minecraft" => "minecraft",
        "浏览器" | "browser" => "google_chrome",
        "谷歌浏览器" | "chrome" => "google_chrome",
        "微软浏览器" | "edge" => "microsoft_edge",
        "火狐浏览器" | "firefox" => "firefox",
        "压缩" | "解压" | "7zip" | "7z" => "7zip",
        "winrar" | "rar" => "winrar",
        "视觉工作室" | "visualstudio" => "visual_studio",
        "前端" | "frontend" | "web" => "visual_studio_code",
        "后端" | "backend" => "visual_studio_code",
        "python" | "python项目" => "python",
        "rust" | "cargo" => "rust",
        "java" => "java",
        "go语言" | "golang" | "go" => "golang",
        "csharp" | "dotnet" | "csharp项目" => "visual_studio",
        "unity" => "unity",
        "虚幻引擎" | "unrealengine" | "ue5" | "ue4" => "unreal_engine",
        "blender" => "blender",
        "cad" | "autocad" => "autodesk_autocad",
        "ps" | "photoshop" => "adobe_photoshop",
        "pr" | "premiere" | "premierepro" => "adobe_premiere",
        "ae" | "aftereffects" => "adobe_after_effect",
        _ => return None,
    };
    Some(target)
}

fn is_generic_folder_name(normalized: &str) -> bool {
    matches!(
        normalized,
        "游戏"
            | "游戏库"
            | "games"
            | "game"
            | "gaming"
            | "文档"
            | "documents"
            | "docs"
            | "下载"
            | "下载内容"
            | "downloads"
            | "download"
            | "图片"
            | "照片"
            | "相册"
            | "pictures"
            | "photos"
            | "images"
            | "视频"
            | "影片"
            | "电影"
            | "videos"
            | "movies"
            | "music"
            | "audio"
            | "音乐"
            | "音频"
            | "工具"
            | "实用工具"
            | "tools"
            | "utilities"
            | "软件"
            | "应用"
            | "apps"
            | "applications"
            | "programs"
            | "备份"
            | "backup"
            | "backups"
            | "压缩包"
            | "归档"
            | "archives"
            | "archive"
            | "设计"
            | "素材"
            | "design"
            | "assets"
            | "教育"
            | "学习"
            | "学校"
            | "education"
            | "study"
            | "工作"
            | "办公"
            | "work"
            | "office"
            | "项目"
            | "代码"
            | "开发"
            | "projects"
            | "project"
            | "code"
            | "dev"
            | "笔记"
            | "notes"
            | "书籍"
            | "图书"
            | "books"
            | "字体"
            | "fonts"
            | "font"
            | "快捷方式"
            | "shortcuts"
    )
}

fn manual_fallback(normalized: &str) -> Option<&'static str> {
    match normalized {
        "钉钉" | "dingtalk" => Some("apps"),
        "崩坏星穹铁道" | "星穹铁道" | "honkaistarrail" | "绝区零" | "zenlesszonezero" | "鸣潮"
        | "wutheringwaves" | "英雄联盟" | "leagueoflegends" | "lol" | "无畏契约" | "valorant"
        | "瓦罗兰特" | "三角洲行动" | "deltaforce" | "黑神话悟空" | "blackmythwukong" => {
            Some("microsoft_games")
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{scan_folder, wildcard_match};
    use crate::catalog::Catalog;
    use crate::memory::SelectionMemory;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn wildcards_match_case_insensitively() {
        assert!(wildcard_match("*.sln", "Demo.sln"));
        assert!(wildcard_match("appmanifest_*.acf", "appmanifest_730.acf"));
        assert!(!wildcard_match("*.csproj", "Cargo.toml"));
        assert!(wildcard_match("options.txt", "OPTIONS.TXT"));
    }

    #[test]
    fn recognizes_common_folders_and_executables() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("icon-data");
        let catalog = Catalog::load(&data_dir).expect("catalog");
        if !catalog.is_ready() {
            return;
        }
        let root = temp_path("recognize");
        fs::create_dir_all(&root).unwrap();
        for name in ["Rust", "微信", "Pictures", "CompletelyUnknownFolder"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        fs::write(
            root.join("Rust").join("Cargo.toml"),
            "[package]\nname='demo'\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("GameApps")).unwrap();
        fs::write(root.join("GameApps").join("steam.exe"), []).unwrap();

        let empty = HashMap::new();
        let memory = SelectionMemory::default();
        let rust = scan_folder(&root.join("Rust"), &catalog, &empty, &memory);
        assert!(rust.icon.is_some(), "Rust should match");
        assert!(rust.selected, "Rust should be selected: {rust:?}");
        let wechat = scan_folder(&root.join("微信"), &catalog, &empty, &memory);
        assert!(wechat.selected, "WeChat should match: {wechat:?}");
        let pictures = scan_folder(&root.join("Pictures"), &catalog, &empty, &memory);
        assert!(pictures.icon.is_some(), "Pictures should match");
        let steam = scan_folder(&root.join("GameApps"), &catalog, &empty, &memory);
        assert!(steam.selected, "steam.exe should be decisive: {steam:?}");
        let unknown = scan_folder(
            &root.join("CompletelyUnknownFolder"),
            &catalog,
            &empty,
            &memory,
        );
        assert!(unknown.icon.is_none() || !unknown.selected);
        let _ = fs::remove_dir_all(root);
    }

    fn temp_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("folder-icon-studio-test-{label}-{nonce}"))
    }
}
