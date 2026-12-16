use crate::catalog::Catalog;
use crate::history::{self, HistoryEntry};
use crate::lang::{Language, category_label, localize, tr};
use crate::matching::match_score;
use crate::memory::SelectionMemory;
use crate::recognize::{Candidate, scan_folder};
use crate::settings::{self, AppTheme, Settings};
use crate::tone::{self, Tone, ToneFilter};
use crate::update::{self, UpdateProgress};
use crate::windows;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Folders,
    History,
}

enum Message {
    UpdateProgress(UpdateProgress),
    UpdateDone(Result<bool, String>),
    ScanDone {
        id: u64,
        folders: Vec<Candidate>,
        error: Option<String>,
    },
    ApplyDone {
        results: Vec<(PathBuf, Result<PathBuf, String>)>,
        tone: Option<Tone>,
    },
    RestoreDone {
        results: Vec<(PathBuf, Result<(), String>)>,
    },
}

pub struct FolderApp {
    data_dir: PathBuf,
    desktop: Option<PathBuf>,
    catalog: Arc<Catalog>,
    page: Page,
    candidates: Vec<Candidate>,
    search: String,
    history: Vec<HistoryEntry>,
    selection_memory: SelectionMemory,
    textures: HashMap<PathBuf, egui::TextureHandle>,
    receiver: Receiver<Message>,
    sender: Sender<Message>,
    scanning: bool,
    scan_id: u64,
    rescan_needed: bool,
    applying: bool,
    restoring: bool,
    update_active: bool,
    update_progress: f32,
    update_status: String,
    status: String,
    error: Option<String>,
    toast: Option<(String, Instant)>,
    picker_path: Option<PathBuf>,
    picker_search: String,
    picker_category: String,
    picker_tone: ToneFilter,
    picker_selected: Option<usize>,
    picker_armed: Option<usize>,
    picker_page: usize,
    folder_tone: ToneFilter,
    pending_import: bool,
    theme: AppTheme,
    applied_theme: AppTheme,
    titlebar_theme: Option<AppTheme>,
    language: Language,
    applied_language: Language,
    history_search: String,
}

impl FolderApp {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> Self {
        let settings = settings::load(&data_dir);
        configure_style(&cc.egui_ctx, settings.theme);
        let mut catalog = Catalog::load(&data_dir).unwrap_or_default();
        catalog.load_custom_icons(&data_dir, &tone::load_index());
        let catalog = Arc::new(catalog);
        let history = history::load(&data_dir);
        let selection_memory = SelectionMemory::load(&data_dir);
        let (sender, receiver) = channel();
        let desktop = find_desktop();
        let update_sender = sender.clone();
        let update_data = data_dir.clone();
        thread::spawn(move || {
            let result = update::update(&update_data, false, |progress| {
                let _ = update_sender.send(Message::UpdateProgress(progress));
            })
            .map(|changed| changed)
            .map_err(|error| format!("{error:#}"));
            let _ = update_sender.send(Message::UpdateDone(result));
        });

        let mut app = Self {
            data_dir,
            desktop,
            catalog,
            page: Page::Folders,
            candidates: Vec::new(),
            search: String::new(),
            history,
            selection_memory,
            textures: HashMap::new(),
            receiver,
            sender,
            scanning: false,
            scan_id: 0,
            rescan_needed: false,
            applying: false,
            restoring: false,
            update_active: true,
            update_progress: 0.0,
            update_status: tr(settings.language, "正在检查更新", "Checking for updates").into(),
            status: String::new(),
            error: None,
            toast: None,
            picker_path: None,
            picker_search: String::new(),
            picker_category: String::new(),
            picker_tone: ToneFilter::All,
            picker_selected: None,
            picker_armed: None,
            picker_page: 0,
            folder_tone: ToneFilter::All,
            pending_import: false,
            theme: settings.theme,
            applied_theme: settings.theme,
            titlebar_theme: None,
            language: settings.language,
            applied_language: settings.language,
            history_search: String::new(),
        };
        app.request_scan();
        app
    }

    fn request_scan(&mut self) {
        if self.scanning {
            self.rescan_needed = true;
            return;
        }
        let Some(desktop) = self.desktop.clone() else {
            self.error = Some(
                tr(
                    self.language,
                    "无法定位桌面目录",
                    "Cannot locate the desktop folder",
                )
                .into(),
            );
            return;
        };
        self.scanning = true;
        self.scan_id += 1;
        let id = self.scan_id;
        let sender = self.sender.clone();
        let catalog = self.catalog.clone();
        let memory = self.selection_memory.clone();
        let applied: HashMap<PathBuf, (String, Option<PathBuf>, Option<Tone>)> = self
            .history
            .iter()
            .map(|entry| {
                (
                    entry.folder.clone(),
                    (
                        entry.icon_name.clone(),
                        Some(PathBuf::from(&entry.icon_file)),
                        entry.tone,
                    ),
                )
            })
            .collect();
        thread::spawn(move || {
            let result = list_desktop_folders(&desktop).and_then(|paths| {
                let mut folders = Vec::with_capacity(paths.len());
                for path in paths {
                    folders.push(scan_folder(&path, &catalog, &applied, &memory));
                }
                folders.sort_by(|a, b| {
                    b.selected
                        .cmp(&a.selected)
                        .then_with(|| b.score.cmp(&a.score))
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
                Ok(folders)
            });
            let (folders, error) = match result {
                Ok(folders) => (folders, None),
                Err(error) => (Vec::new(), Some(format!("{error:#}"))),
            };
            let _ = sender.send(Message::ScanDone { id, folders, error });
        });
    }

    fn process_messages(&mut self, ctx: &egui::Context) {
        let language = self.language;
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::UpdateProgress(progress) => {
                    self.update_status = localize(language, &progress.stage);
                    if progress.total > 0 {
                        self.update_progress =
                            (progress.done as f32 / progress.total as f32).clamp(0.0, 1.0);
                    } else if progress.done > 0 {
                        self.update_progress = 1.0;
                    }
                }
                Message::UpdateDone(result) => {
                    self.update_active = false;
                    match result {
                        Ok(changed) => {
                            if changed {
                                match Catalog::load(&self.data_dir) {
                                    Ok(mut catalog) => {
                                        catalog
                                            .load_custom_icons(&self.data_dir, &tone::load_index());
                                        self.catalog = Arc::new(catalog);
                                        self.status = format!(
                                            "{} · {} {}",
                                            tr(language, "图标库已更新", "Icon library updated"),
                                            self.catalog.icons.len(),
                                            tr(language, "个图标", "icons")
                                        );
                                        self.rescan_needed = true;
                                        if !self.scanning {
                                            self.request_scan();
                                        }
                                    }
                                    Err(error) => {
                                        self.error = Some(format!(
                                            "{}: {error:#}",
                                            tr(
                                                language,
                                                "图标库加载失败",
                                                "Failed to load icon library"
                                            )
                                        ));
                                    }
                                }
                            } else {
                                self.status = self.update_status.clone();
                            }
                        }
                        Err(error) => {
                            self.update_status = tr(
                                language,
                                "更新失败，使用本地图标库",
                                "Update failed; using the local icon library",
                            )
                            .into();
                            if !self.catalog.is_ready() {
                                self.error = Some(error);
                            }
                        }
                    }
                }
                Message::ScanDone { id, folders, error } => {
                    if id != self.scan_id {
                        continue;
                    }
                    self.scanning = false;
                    if let Some(error) = error {
                        self.error = Some(error);
                    }
                    let previous: HashMap<PathBuf, Candidate> = self
                        .candidates
                        .drain(..)
                        .map(|candidate| (candidate.path.clone(), candidate))
                        .collect();
                    let selected_history: HashSet<PathBuf> = self
                        .history
                        .iter()
                        .map(|entry| entry.folder.clone())
                        .collect();
                    self.candidates = folders;
                    for candidate in &mut self.candidates {
                        candidate.applied = selected_history.contains(&candidate.path);
                        if let Some(old) = previous.get(&candidate.path) {
                            candidate.selected = old.selected;
                            candidate.icon = old.icon;
                            candidate.current_icon = old.current_icon;
                            candidate.applied_icon_file = old.applied_icon_file.clone();
                            candidate.applied_tone = old.applied_tone;
                        }
                    }
                    self.status = format!(
                        "{} {} {}",
                        tr(language, "发现", "Found"),
                        self.candidates.len(),
                        tr(language, "个文件夹", "folders")
                    );
                    if self.rescan_needed {
                        self.rescan_needed = false;
                        self.request_scan();
                    }
                }
                Message::ApplyDone { results, tone } => {
                    self.applying = false;
                    self.history = history::load(&self.data_dir);
                    let mut succeeded = 0;
                    let mut failed = Vec::new();
                    for (path, result) in results {
                        match result {
                            Ok(applied_file) => {
                                succeeded += 1;
                                if let Some(candidate) = self
                                    .candidates
                                    .iter_mut()
                                    .find(|candidate| candidate.path == path)
                                {
                                    candidate.applied = true;
                                    candidate.applied_icon_file = Some(applied_file);
                                    candidate.applied_tone = tone;
                                    candidate.current_icon = candidate.icon;
                                }
                            }
                            Err(error) => failed.push(format!(
                                "{}：{error}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            )),
                        }
                    }
                    self.status = match tone {
                        Some(tone) => match language {
                            Language::Zh => {
                                format!("已应用{}图标 {succeeded} 个", tone.label(language))
                            }
                            Language::En => format!(
                                "Applied {} icons to {succeeded} folders",
                                tone.label(language)
                            ),
                        },
                        None => match language {
                            Language::Zh => format!("已替换 {succeeded} 个文件夹图标"),
                            Language::En => {
                                format!("Replaced icons for {succeeded} folders")
                            }
                        },
                    };
                    self.toast = Some((self.status.clone(), Instant::now()));
                    if !failed.is_empty() {
                        self.error = Some(failed.join("\n"));
                    }
                }
                Message::RestoreDone { results } => {
                    self.restoring = false;
                    self.history = history::load(&self.data_dir);
                    let mut succeeded = 0;
                    let mut failed = Vec::new();
                    for (path, result) in results {
                        match result {
                            Ok(()) => {
                                succeeded += 1;
                                if let Some(candidate) = self
                                    .candidates
                                    .iter_mut()
                                    .find(|candidate| candidate.path == path)
                                {
                                    candidate.applied = false;
                                    candidate.current_icon = None;
                                    candidate.applied_icon_file = None;
                                    candidate.applied_tone = None;
                                }
                            }
                            Err(error) => failed.push(format!(
                                "{}：{error}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            )),
                        }
                    }
                    self.status = match language {
                        Language::Zh => format!("已恢复 {succeeded} 个文件夹"),
                        Language::En => format!("Restored {succeeded} folders"),
                    };
                    self.toast = Some((self.status.clone(), Instant::now()));
                    if !failed.is_empty() {
                        self.error = Some(failed.join("\n"));
                    }
                }
            }
        }
        if let Some((_, started)) = &self.toast {
            if started.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            }
        }
        let _ = ctx;
    }

    fn start_apply(&mut self, tone: Option<Tone>) {
        let paths: Vec<PathBuf> = self
            .candidates
            .iter()
            .filter(|candidate| candidate.selected)
            .map(|candidate| candidate.path.clone())
            .collect();
        self.start_apply_paths(paths, tone, false);
    }

    fn start_apply_for(&mut self, paths: Vec<PathBuf>) {
        self.start_apply_paths(paths, None, true);
    }

    fn start_apply_paths(&mut self, paths: Vec<PathBuf>, tone: Option<Tone>, force: bool) {
        if self.applying || self.restoring || !self.catalog.is_ready() {
            return;
        }
        let selected_paths: HashSet<PathBuf> = paths.into_iter().collect();
        let jobs: Vec<(PathBuf, usize, String)> = self
            .candidates
            .iter()
            .filter(|candidate| {
                selected_paths.contains(&candidate.path) && candidate.icon.is_some()
            })
            .filter_map(|candidate| {
                let icon = candidate.icon?;
                let record = self.catalog.icons.get(icon)?;
                if !force
                    && tone.is_none()
                    && candidate.applied
                    && candidate.current_icon == Some(icon)
                {
                    return None;
                }
                Some((candidate.path.clone(), icon, record.name.clone()))
            })
            .collect();
        if jobs.is_empty() {
            self.toast = Some((
                tr(self.language, "没有需要替换的项目", "Nothing new to apply").into(),
                Instant::now(),
            ));
            return;
        }
        self.applying = true;
        self.status = match tone {
            Some(tone) => match self.language {
                Language::Zh => format!("正在生成并应用{}图标", tone.label(self.language)),
                Language::En => format!(
                    "Generating and applying {} icons",
                    tone.label(self.language)
                ),
            },
            None => match self.language {
                Language::Zh => format!("正在替换 {} 个图标", jobs.len()),
                Language::En => format!("Replacing {} folder icons", jobs.len()),
            },
        };
        let language = self.language;
        let sender = self.sender.clone();
        let data_dir = self.data_dir.clone();
        let catalog = self.catalog.clone();
        thread::spawn(move || {
            let mut history = history::load(&data_dir);
            let mut results = Vec::with_capacity(jobs.len());
            for (folder, icon_index, icon_name) in jobs {
                let icon_file = match tone {
                    Some(tone) => {
                        match tone::ensure_variant(&data_dir, &catalog, icon_index, tone) {
                            Ok(path) => path,
                            Err(error) => {
                                results.push((
                                    folder,
                                    Err(format!(
                                        "{}: {error:#}",
                                        match language {
                                            Language::Zh =>
                                                format!("无法生成{}图标", tone.label(language)),
                                            Language::En => format!(
                                                "Failed to generate {} icon",
                                                tone.label(language)
                                            ),
                                        }
                                    )),
                                ));
                                continue;
                            }
                        }
                    }
                    None => catalog.icons[icon_index].file.clone(),
                };
                let previous = history
                    .iter()
                    .rev()
                    .find(|entry| entry.folder == folder)
                    .cloned();
                match windows::apply_icon(&data_dir, &folder, &icon_file, &icon_name) {
                    Ok(mut outcome) => {
                        outcome.entry.tone = tone;
                        if let Some(previous) = previous {
                            outcome.entry.original_folder_attributes =
                                previous.original_folder_attributes;
                            outcome.entry.original_ini_attributes =
                                previous.original_ini_attributes;
                            outcome.entry.original_ini_backup = previous.original_ini_backup;
                        }
                        history.retain(|entry| entry.folder != folder);
                        history.push(outcome.entry.clone());
                        if let Err(error) = history::save(&data_dir, &history) {
                            let _ = windows::restore(&outcome.entry);
                            history.retain(|entry| entry.folder != folder);
                            results.push((
                                folder,
                                Err(format!(
                                    "{}: {error:#}",
                                    tr(
                                        language,
                                        "恢复记录保存失败，已撤销本次修改",
                                        "Failed to save restore record; changes rolled back"
                                    )
                                )),
                            ));
                        } else {
                            results.push((folder, Ok(icon_file)));
                        }
                    }
                    Err(error) => results.push((folder, Err(format!("{error:#}")))),
                }
            }
            let _ = sender.send(Message::ApplyDone { results, tone });
        });
    }

    fn start_restore(&mut self, folders: Vec<PathBuf>) {
        if self.restoring || self.applying || folders.is_empty() {
            return;
        }
        let entries: Vec<HistoryEntry> = self
            .history
            .iter()
            .filter(|entry| folders.contains(&entry.folder))
            .cloned()
            .collect();
        if entries.is_empty() {
            return;
        }
        self.restoring = true;
        self.status = tr(self.language, "正在恢复文件夹", "Restoring folders").into();
        let sender = self.sender.clone();
        let data_dir = self.data_dir.clone();
        thread::spawn(move || {
            let mut history = history::load(&data_dir);
            let mut results = Vec::new();
            for entry in entries {
                let result = windows::restore(&entry).map_err(|error| format!("{error:#}"));
                if result.is_ok() {
                    history.retain(|item| item.folder != entry.folder);
                    let _ = history::save(&data_dir, &history);
                }
                results.push((entry.folder.clone(), result));
            }
            let _ = sender.send(Message::RestoreDone { results });
        });
    }

    fn start_force_update(&mut self) {
        if self.update_active {
            return;
        }
        self.update_active = true;
        self.update_progress = 0.0;
        self.update_status = tr(self.language, "正在检查更新", "Checking for updates").into();
        let sender = self.sender.clone();
        let data_dir = self.data_dir.clone();
        thread::spawn(move || {
            let result = update::update(&data_dir, true, |progress| {
                let _ = sender.send(Message::UpdateProgress(progress));
            })
            .map(|changed| changed)
            .map_err(|error| format!("{error:#}"));
            let _ = sender.send(Message::UpdateDone(result));
        });
    }

    fn filtered_candidates(&self) -> Vec<usize> {
        let query = self.search.trim();
        self.candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                query.is_empty()
                    || match_score(query, &candidate.name, "") > 0
                    || candidate
                        .icon
                        .and_then(|index| self.catalog.icons.get(index))
                        .is_some_and(|icon| match_score(query, &icon.name, &icon.search) > 0)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn selected_count(&self) -> usize {
        self.candidates
            .iter()
            .filter(|candidate| candidate.selected && candidate.icon.is_some())
            .count()
    }

    fn open_picker(&mut self, path: PathBuf) {
        self.picker_path = Some(path);
        self.picker_search.clear();
        self.picker_category.clear();
        self.picker_tone = self.folder_tone;
        self.picker_selected = None;
        self.picker_armed = None;
        self.picker_page = 0;
    }

    fn picker_icons(&self) -> Vec<usize> {
        let query = self.picker_search.trim();
        let category = self.picker_category.trim().to_lowercase();
        let recommended = self
            .picker_path
            .as_ref()
            .and_then(|path| self.candidates.iter().find(|c| &c.path == path))
            .and_then(|candidate| candidate.icon);
        let mut results: Vec<(i32, usize)> = self
            .catalog
            .icons
            .iter()
            .enumerate()
            .filter(|(_, icon)| {
                self.picker_tone.matches(icon.tone)
                    && (category.is_empty()
                        || icon.category.to_lowercase().starts_with(&category)
                        || icon
                            .categories
                            .iter()
                            .any(|item| item.to_lowercase().starts_with(&category)))
            })
            .map(|(index, icon)| {
                let relevance = if query.is_empty() {
                    let mut score = if Some(index) == recommended { 5_000 } else { 0 };
                    if let Some(path) = &self.picker_path {
                        if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                            score += match_score(name, &icon.name, &icon.search) / 4;
                        }
                    }
                    score
                } else {
                    match_score(query, &icon.name, &icon.search)
                };
                (relevance, index)
            })
            .filter(|(relevance, _)| query.is_empty() || *relevance > 0)
            .collect();
        results.sort_by(|(score_a, index_a), (score_b, index_b)| {
            score_b.cmp(score_a).then_with(|| {
                self.catalog.icons[*index_a]
                    .name
                    .to_lowercase()
                    .cmp(&self.catalog.icons[*index_b].name.to_lowercase())
            })
        });
        results.into_iter().map(|(_, index)| index).collect()
    }

    fn import_custom_icon(&mut self, source: &Path) -> anyhow::Result<()> {
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("ico")
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "ico" | "png") {
            anyhow::bail!(tr(
                self.language,
                "仅支持 ICO 或 PNG",
                "Only ICO or PNG files are supported"
            ));
        }
        let directory = self.data_dir.join("custom-icons");
        fs::create_dir_all(&directory)?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let stem = source
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("custom")
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            .collect::<String>();
        let name = if stem.is_empty() {
            format!("custom_{nonce}")
        } else {
            stem
        };
        let destination = directory.join(format!("{name}-{nonce}.ico"));
        if extension == "ico" {
            fs::copy(source, &destination)?;
        } else {
            let image = image::open(source)?.to_rgba8();
            tone::write_multisize_ico(&image, &destination)?;
        }
        let mut catalog = (*self.catalog).clone();
        let tone = tone::resolve(&destination, &tone::load_index());
        let index = catalog.add_custom_icon(name, destination, tone);
        self.catalog = Arc::new(catalog);
        self.picker_selected = Some(index);
        self.picker_armed = Some(index);
        self.picker_search.clear();
        self.picker_category.clear();
        self.picker_tone = ToneFilter::All;
        self.picker_page = 0;
        Ok(())
    }

    fn remember_candidate_choice(&mut self, path: &Path) {
        let Some(candidate) = self
            .candidates
            .iter()
            .find(|candidate| candidate.path == path)
        else {
            return;
        };
        let Some(icon) = candidate
            .icon
            .and_then(|index| self.catalog.icons.get(index))
        else {
            return;
        };
        self.selection_memory
            .remember(&self.data_dir, path, &candidate.name, &icon.name);
    }

    fn save_preferences(&self) {
        let _ = settings::save(
            &self.data_dir,
            &Settings {
                theme: self.theme,
                language: self.language,
            },
        );
    }

    fn category_options(&self) -> Vec<String> {
        let mut categories: HashSet<String> = HashSet::new();
        for icon in &self.catalog.icons {
            if !icon.category.is_empty() {
                categories.insert(icon.category.split('.').next().unwrap_or("").to_string());
            }
            for category in &icon.categories {
                if let Some(top) = category.split('.').next() {
                    if !top.is_empty() {
                        categories.insert(top.to_string());
                    }
                }
            }
        }
        let mut categories: Vec<String> =
            categories.into_iter().filter(|s| !s.is_empty()).collect();
        categories.sort();
        categories
    }
}

impl eframe::App for FolderApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.process_messages(ctx);
        if self.update_active || self.scanning || self.applying || self.restoring {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        if self.titlebar_theme != Some(self.theme) {
            crate::titlebar::sync(frame, self.theme);
            self.titlebar_theme = Some(self.theme);
        }
        if self.language != self.applied_language {
            let title = tr(self.language, "文件夹图标工坊", "Folder Icon Studio");
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.to_string()));
            self.applied_language = self.language;
        }

        let palette = Palette::new(self.theme);
        if self.theme != self.applied_theme {
            configure_style(ctx, self.theme);
            self.applied_theme = self.theme;
        }
        egui::SidePanel::left("navigation")
            .exact_width(190.0)
            .frame(egui::Frame::NONE.fill(palette.side))
            .show(ctx, |ui| {
                ui.add_space(26.0);
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.label(
                        egui::RichText::new("FOLDER")
                            .size(22.0)
                            .strong()
                            .color(ACCENT),
                    );
                });
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    ui.label(
                        egui::RichText::new("ICON STUDIO")
                            .size(11.0)
                            .color(palette.muted),
                    );
                });
                ui.add_space(34.0);
                if nav_button(
                    ui,
                    tr(self.language, "桌面文件夹", "Desktop folders"),
                    self.page == Page::Folders,
                ) {
                    self.page = Page::Folders;
                }
                if nav_button(
                    ui,
                    tr(self.language, "恢复记录", "Restore history"),
                    self.page == Page::History,
                ) {
                    self.page = Page::History;
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        if ui
                            .button(tr(self.language, "检查更新", "Check updates"))
                            .clicked()
                        {
                            self.start_force_update();
                        }
                        if self.update_active {
                            ui.spinner();
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        if ui.button(self.theme.label(self.language)).clicked() {
                            self.theme = self.theme.toggle();
                            self.save_preferences();
                        }
                        if ui.button(self.language.switch_label()).clicked() {
                            self.language = self.language.toggle();
                            self.save_preferences();
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        ui.label(
                            egui::RichText::new(if self.language == Language::Zh {
                                format!("{} 个图标", self.catalog.icons.len())
                            } else {
                                format!("{} icons", self.catalog.icons.len())
                            })
                            .size(11.0)
                            .color(palette.faint),
                        );
                    });
                    ui.add_space(12.0);
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(palette.background)
                    .inner_margin(egui::Margin::same(28)),
            )
            .show(ctx, |ui| match self.page {
                Page::Folders => self.folders_ui(ctx, ui),
                Page::History => self.history_ui(ctx, ui),
            });

        if self.picker_path.is_some() {
            self.picker_window(ctx);
        }
        if self.error.is_some() {
            self.error_window(ctx);
        }
        if let Some((message, _)) = &self.toast {
            egui::Area::new(egui::Id::new("toast"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-28.0, -24.0))
                .show(ctx, |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(egui::RichText::new(message).size(13.0));
                    });
                });
        }
    }
}

impl FolderApp {
    fn folders_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let palette = Palette::new(self.theme);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new(tr(self.language, "桌面文件夹", "Desktop folders"))
                        .size(26.0)
                        .strong(),
                );
                if let Some(desktop) = &self.desktop {
                    ui.label(
                        egui::RichText::new(desktop.display().to_string())
                            .size(11.0)
                            .color(palette.muted),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply_enabled = !self.applying && self.selected_count() > 0;
                let button = egui::Button::new(if self.applying {
                    tr(self.language, "正在处理", "Applying")
                } else {
                    tr(self.language, "一键替换", "Apply icons")
                })
                .min_size(egui::vec2(112.0, 40.0))
                .fill(ACCENT);
                if ui.add_enabled(apply_enabled, button).clicked() {
                    self.start_apply(None);
                }
                let scan_button = egui::Button::new(if self.scanning {
                    tr(self.language, "扫描中", "Scanning")
                } else {
                    tr(self.language, "重新扫描", "Rescan")
                })
                .min_size(egui::vec2(104.0, 40.0));
                if ui.add_enabled(!self.scanning, scan_button).clicked() {
                    self.request_scan();
                }
            });
        });
        ui.add_space(20.0);

        ui.horizontal_wrapped(|ui| {
            let search_width = (ui.available_width() * 0.30).clamp(180.0, 300.0);
            let search = egui::TextEdit::singleline(&mut self.search)
                .hint_text(tr(self.language, "搜索", "Search"))
                .desired_width(search_width)
                .margin(egui::vec2(12.0, 9.0));
            ui.add(search);
            if ui
                .button(tr(self.language, "全选推荐", "Select recommended"))
                .clicked()
            {
                for candidate in &mut self.candidates {
                    if candidate.score >= 75 && candidate.icon.is_some() {
                        candidate.selected = true;
                    }
                }
            }
            if ui.button(tr(self.language, "全选", "Select all")).clicked() {
                for candidate in &mut self.candidates {
                    if candidate.icon.is_some() {
                        candidate.selected = true;
                    }
                }
            }
            if ui
                .button(tr(self.language, "清空选择", "Clear selection"))
                .clicked()
            {
                for candidate in &mut self.candidates {
                    candidate.selected = false;
                }
            }
            ui.separator();
            let tone_enabled = !self.applying && !self.restoring && self.selected_count() > 0;
            if ui
                .add_enabled(
                    tone_enabled,
                    egui::Button::new(tr(self.language, "应用深色", "Apply dark")),
                )
                .clicked()
            {
                self.start_apply(Some(Tone::Dark));
            }
            if ui
                .add_enabled(
                    tone_enabled,
                    egui::Button::new(tr(self.language, "应用浅色", "Apply light")),
                )
                .clicked()
            {
                self.start_apply(Some(Tone::Light));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(if self.language == Language::Zh {
                        format!("已选择 {}", self.selected_count())
                    } else {
                        format!("{} selected", self.selected_count())
                    })
                    .color(ACCENT),
                );
            });
        });
        ui.add_space(10.0);

        if self.update_active && !self.catalog.is_ready() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    ui.label(&self.update_status);
                    let fraction = if self.update_progress > 0.0 {
                        self.update_progress
                    } else {
                        0.0
                    };
                    ui.add(egui::ProgressBar::new(fraction).animate(true));
                });
            });
        }

        let indices = self.filtered_candidates();
        let mut action_picker: Option<PathBuf> = None;
        let mut preview_picker: Option<PathBuf> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.candidates.is_empty() && !self.scanning {
                    ui.add_space(70.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(tr(
                                self.language,
                                "没有发现文件夹",
                                "No folders found",
                            ))
                            .size(16.0)
                            .color(palette.faint),
                        );
                    });
                }
                for index in indices {
                    let Some(candidate) = self.candidates.get_mut(index) else {
                        continue;
                    };
                    let path = candidate.path.clone();
                    let icon_index = candidate.icon.or(candidate.current_icon);
                    let icon_path = candidate
                        .applied_icon_file
                        .clone()
                        .filter(|_| candidate.applied)
                        .or_else(|| {
                            icon_index
                                .and_then(|i| self.catalog.icons.get(i))
                                .map(|i| i.file.clone())
                        });
                    egui::Frame::group(ui.style())
                        .fill(palette.card)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add_space(2.0);
                                let checkbox = egui::Checkbox::new(&mut candidate.selected, "");
                                ui.add(checkbox);
                                let texture = icon_path
                                    .as_deref()
                                    .and_then(|path| get_texture(&mut self.textures, ctx, path));
                                let preview_clicked = if let Some(texture) = texture {
                                    ui.add(
                                        egui::Button::image(
                                            egui::Image::new(texture)
                                                .fit_to_exact_size(egui::vec2(38.0, 38.0)),
                                        )
                                        .min_size(egui::vec2(44.0, 44.0))
                                        .frame(false),
                                    )
                                    .clicked()
                                } else {
                                    ui.button(tr(self.language, "图标", "Icon")).clicked()
                                };
                                if preview_clicked {
                                    preview_picker = Some(path.clone());
                                }
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&candidate.name)
                                                .size(15.0)
                                                .strong(),
                                        )
                                        .truncate(),
                                    );
                                    let icon_name = candidate
                                        .icon
                                        .and_then(|i| self.catalog.icons.get(i))
                                        .map(|icon| icon.name.replace(['_', '-'], " "))
                                        .unwrap_or_else(|| {
                                            tr(self.language, "通用文件夹", "Generic folder").into()
                                        });
                                    let status_color = if candidate.applied {
                                        egui::Color32::from_rgb(61, 145, 83)
                                    } else if candidate.icon.is_some() {
                                        palette.muted
                                    } else {
                                        palette.faint
                                    };
                                    let status = if candidate.applied {
                                        match self.language {
                                            Language::Zh => format!("已替换 · {icon_name}"),
                                            Language::En => format!("Applied · {icon_name}"),
                                        }
                                    } else {
                                        icon_name
                                    };
                                    ui.label(
                                        egui::RichText::new(status).size(11.0).color(status_color),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button(tr(self.language, "更换", "Change")).clicked()
                                        {
                                            action_picker = Some(path.clone());
                                        }
                                        if candidate.score > 0 {
                                            let badge = match (
                                                self.language,
                                                if candidate.score >= 180 {
                                                    0
                                                } else if candidate.score >= 100 {
                                                    1
                                                } else if candidate.score >= 64 {
                                                    2
                                                } else {
                                                    3
                                                },
                                            ) {
                                                (Language::Zh, 0) => "已记住",
                                                (Language::Zh, 1) => "精准",
                                                (Language::Zh, 2) => "推荐",
                                                (Language::Zh, _) => "可修改",
                                                (Language::En, 0) => "Remembered",
                                                (Language::En, 1) => "Exact",
                                                (Language::En, 2) => "Recommended",
                                                (Language::En, _) => "Custom",
                                            };
                                            ui.label(
                                                egui::RichText::new(badge)
                                                    .size(11.0)
                                                    .color(palette.muted),
                                            );
                                            ui.add_space(10.0);
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(7.0);
                }
                ui.add_space(12.0);
            });
        if let Some(path) = preview_picker {
            action_picker = Some(path);
        }
        if let Some(path) = action_picker {
            self.open_picker(path);
        }
    }

    fn history_ui(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let palette = Palette::new(self.theme);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(tr(self.language, "恢复记录", "Restore history"))
                    .size(26.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = !self.restoring && !self.history.is_empty();
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(tr(self.language, "全部恢复", "Restore all"))
                            .min_size(egui::vec2(110.0, 38.0)),
                    )
                    .clicked()
                {
                    let paths = self
                        .history
                        .iter()
                        .map(|entry| entry.folder.clone())
                        .collect();
                    self.start_restore(paths);
                }
            });
        });
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.history_search)
                    .hint_text(tr(self.language, "搜索", "Search"))
                    .desired_width(300.0)
                    .margin(egui::vec2(12.0, 9.0)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(if self.language == Language::Zh {
                        format!("{} 条记录", self.history.len())
                    } else {
                        format!("{} records", self.history.len())
                    })
                    .color(palette.muted),
                );
            });
        });
        ui.add_space(12.0);
        let query = self.history_search.to_lowercase();
        let entries: Vec<HistoryEntry> = self
            .history
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || entry.folder_name.to_lowercase().contains(&query)
                    || entry.icon_name.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        let mut restore_path: Option<PathBuf> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            if entries.is_empty() {
                ui.add_space(70.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(tr(
                            self.language,
                            "暂无恢复记录",
                            "No restore history",
                        ))
                        .size(16.0)
                        .color(palette.faint),
                    );
                });
            }
            for entry in entries {
                let recorded_path = PathBuf::from(&entry.icon_file);
                let icon_path = if recorded_path.is_file() {
                    Some(recorded_path)
                } else {
                    self.catalog
                        .resolve(&entry.icon_name)
                        .and_then(|index| self.catalog.icons.get(index))
                        .map(|icon| icon.file.clone())
                };
                egui::Frame::group(ui.style())
                    .fill(palette.card)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            paint_icon(
                                ui,
                                ctx,
                                &mut self.textures,
                                icon_path.as_deref(),
                                egui::vec2(38.0, 38.0),
                            );
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(&entry.folder_name).size(15.0).strong(),
                                );
                                ui.label(
                                    egui::RichText::new(entry.folder.display().to_string())
                                        .size(11.0)
                                        .color(palette.faint),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            !self.restoring,
                                            egui::Button::new(tr(self.language, "恢复", "Restore")),
                                        )
                                        .clicked()
                                    {
                                        restore_path = Some(entry.folder.clone());
                                    }
                                    ui.label(
                                        egui::RichText::new(
                                            entry.icon_name.replace(['_', '-'], " "),
                                        )
                                        .size(11.0)
                                        .color(palette.muted),
                                    );
                                    ui.add_space(16.0);
                                },
                            );
                        });
                    });
                ui.add_space(7.0);
            }
        });
        if let Some(path) = restore_path {
            self.start_restore(vec![path]);
        }
    }

    fn picker_window(&mut self, ctx: &egui::Context) {
        let target_name = self
            .picker_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut open = true;
        egui::Window::new(if self.language == Language::Zh {
            format!("选择图标 · {target_name}")
        } else {
            format!("Choose icon · {target_name}")
        })
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(592.0)
        .default_height(396.0)
        .min_width(548.0)
        .min_height(356.0)
        .max_height(560.0)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(7.0, 6.0);
            ui.horizontal(|ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.picker_search)
                        .hint_text(tr(self.language, "搜索图标", "Search icons"))
                        .desired_width(214.0)
                        .margin(egui::vec2(9.0, 6.0)),
                );
                if response.changed() {
                    self.picker_page = 0;
                }
                ui.separator();
                for (label, filter) in [
                    (tr(self.language, "全部明暗", "All tones"), ToneFilter::All),
                    (tr(self.language, "深色", "Dark"), ToneFilter::Dark),
                    (tr(self.language, "浅色", "Light"), ToneFilter::Light),
                ] {
                    if ui
                        .selectable_label(self.picker_tone == filter, label)
                        .clicked()
                    {
                        self.picker_tone = filter;
                        self.picker_page = 0;
                    }
                }
                egui::ComboBox::from_id_salt("icon-category")
                    .selected_text(if self.picker_category.is_empty() {
                        tr(self.language, "全部分类", "All categories").to_string()
                    } else {
                        category_label(self.language, &self.picker_category)
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                self.picker_category.is_empty(),
                                tr(self.language, "全部分类", "All categories"),
                            )
                            .clicked()
                        {
                            self.picker_category.clear();
                            self.picker_page = 0;
                        }
                        for category in self.category_options() {
                            if ui
                                .selectable_label(
                                    self.picker_category == category,
                                    category_label(self.language, &category),
                                )
                                .clicked()
                            {
                                self.picker_category = category;
                                self.picker_page = 0;
                            }
                        }
                    });
            });
            ui.add_space(4.0);
            let indices = self.picker_icons();
            let page_size = 42;
            let pages = indices.len().div_ceil(page_size).max(1);
            self.picker_page = self.picker_page.min(pages - 1);
            let start = self.picker_page * page_size;
            let end = (start + page_size).min(indices.len());
            let page_indices = indices[start..end].to_vec();
            let current = self.picker_path.as_ref().and_then(|path| {
                self.candidates
                    .iter()
                    .find(|candidate| &candidate.path == path)
                    .and_then(|candidate| candidate.icon)
            });
            let chosen = self.picker_selected.or(current);
            let armed = self.picker_armed;
            let mut picked: Option<usize> = None;
            let mut apply_picked: Option<usize> = None;
            let grid_height = (ui.available_height() - 48.0).max(108.0);
            egui::ScrollArea::vertical()
                .max_height(grid_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("picker-grid")
                        .num_columns(6)
                        .spacing(egui::vec2(4.0, 4.0))
                        .show(ui, |ui| {
                            for (position, icon_index) in page_indices.into_iter().enumerate() {
                                let icon = &self.catalog.icons[icon_index];
                                let path = icon.file.clone();
                                let texture = get_texture(&mut self.textures, ctx, &path);
                                let selected = chosen == Some(icon_index);
                                ui.vertical(|ui| {
                                    ui.set_width(82.0);
                                    let button = if let Some(texture) = texture {
                                        egui::Button::image(
                                            egui::Image::new(texture)
                                                .fit_to_exact_size(egui::vec2(40.0, 40.0)),
                                        )
                                        .min_size(egui::vec2(78.0, 46.0))
                                        .selected(selected)
                                    } else {
                                        egui::Button::new("ICO")
                                            .min_size(egui::vec2(78.0, 46.0))
                                            .selected(selected)
                                    };
                                    let response = ui.add(button);
                                    if response.clicked() || response.double_clicked() {
                                        if response.double_clicked() || armed == Some(icon_index) {
                                            apply_picked = Some(icon_index);
                                        } else {
                                            picked = Some(icon_index);
                                        }
                                    }
                                    let label_response = ui.add_sized(
                                        [82.0, 15.0],
                                        egui::Label::new(
                                            egui::RichText::new(icon.name.replace(['_', '-'], " "))
                                                .size(9.5)
                                                .color(if selected {
                                                    ACCENT
                                                } else {
                                                    ui.visuals().text_color()
                                                }),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if label_response.clicked() || label_response.double_clicked() {
                                        if label_response.double_clicked()
                                            || armed == Some(icon_index)
                                        {
                                            apply_picked = Some(icon_index);
                                        } else {
                                            picked = Some(icon_index);
                                        }
                                    }
                                });
                                if position % 6 == 5 {
                                    ui.end_row();
                                }
                            }
                        });
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button(tr(self.language, "导入本地图标", "Import icon"))
                    .clicked()
                    && !self.pending_import
                {
                    self.pending_import = true;
                    if let Some(source) = rfd::FileDialog::new()
                        .add_filter(tr(self.language, "图标", "Icons"), &["ico", "png"])
                        .pick_file()
                    {
                        if let Err(error) = self.import_custom_icon(&source) {
                            self.error = Some(format!(
                                "{}: {error:#}",
                                tr(self.language, "图标导入失败", "Failed to import icon")
                            ));
                        }
                    }
                    self.pending_import = false;
                }
                if ui
                    .button(tr(self.language, "恢复原图标", "Restore default"))
                    .clicked()
                {
                    if let Some(path) = self.picker_path.clone() {
                        self.start_restore(vec![path]);
                        self.picker_path = None;
                    }
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.picker_page > 0,
                        egui::Button::new(tr(self.language, "上一页", "Previous")),
                    )
                    .clicked()
                {
                    self.picker_page -= 1;
                }
                ui.label(format!("{} / {}", self.picker_page + 1, pages));
                if ui
                    .add_enabled(
                        self.picker_page + 1 < pages,
                        egui::Button::new(tr(self.language, "下一页", "Next")),
                    )
                    .clicked()
                {
                    self.picker_page += 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(if self.language == Language::Zh {
                        format!("{} 个图标", indices.len())
                    } else {
                        format!("{} icons", indices.len())
                    });
                });
            });
            if let Some(icon_index) = picked {
                self.picker_selected = Some(icon_index);
                self.picker_armed = Some(icon_index);
            }
            if let Some(icon_index) = apply_picked {
                if let Some(path) = self.picker_path.clone() {
                    if let Some(candidate) = self
                        .candidates
                        .iter_mut()
                        .find(|candidate| candidate.path == path)
                    {
                        candidate.icon = Some(icon_index);
                        candidate.selected = true;
                        candidate.applied_tone = Some(self.catalog.icons[icon_index].tone);
                    }
                    self.remember_candidate_choice(&path);
                    self.start_apply_for(vec![path]);
                    self.picker_path = None;
                }
            }
        });
        if !open {
            self.picker_path = None;
        }
    }

    fn error_window(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let error = localize(self.language, &self.error.clone().unwrap_or_default());
        egui::Window::new(tr(self.language, "提示", "Notice"))
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        ui.label(error);
                    });
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr(self.language, "确定", "OK")).clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.error = None;
        }
    }
}

fn nav_button(ui: &mut egui::Ui, text: &str, selected: bool) -> bool {
    let button = egui::Button::new(egui::RichText::new(text).size(14.0).color(if selected {
        ACCENT
    } else {
        ui.visuals().widgets.noninteractive.fg_stroke.color
    }))
    .fill(if selected {
        ui.visuals().selection.bg_fill
    } else {
        egui::Color32::TRANSPARENT
    })
    .min_size(egui::vec2(154.0, 42.0));
    let response = ui.add_space(4.0);
    let _ = response;
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        clicked = ui.add(button).clicked();
    });
    clicked
}

fn paint_icon(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    textures: &mut HashMap<PathBuf, egui::TextureHandle>,
    path: Option<&Path>,
    size: egui::Vec2,
) {
    if let Some(path) = path {
        let texture = get_texture(textures, ctx, path);
        if let Some(texture) = texture {
            ui.add(
                egui::Image::new(texture)
                    .fit_to_exact_size(size)
                    .maintain_aspect_ratio(true),
            );
            return;
        }
    }
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect.shrink(5.0), 5.0, ui.visuals().faint_bg_color);
}

fn get_texture<'a>(
    textures: &'a mut HashMap<PathBuf, egui::TextureHandle>,
    ctx: &egui::Context,
    path: &Path,
) -> Option<&'a egui::TextureHandle> {
    if textures.len() > 420 {
        textures.clear();
    }
    if !textures.contains_key(path) {
        if let Some(texture) = load_texture(ctx, path) {
            textures.insert(path.to_path_buf(), texture);
        }
    }
    textures.get(path)
}

fn load_texture(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let bytes = fs::read(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let color =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], image.as_raw());
    Some(ctx.load_texture(
        path.to_string_lossy().into_owned(),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

const ACCENT: egui::Color32 = egui::Color32::from_rgb(104, 157, 214);

#[derive(Clone, Copy)]
struct Palette {
    side: egui::Color32,
    background: egui::Color32,
    card: egui::Color32,
    muted: egui::Color32,
    faint: egui::Color32,
}

impl Palette {
    fn new(theme: AppTheme) -> Self {
        match theme {
            AppTheme::Graphite => Self {
                side: egui::Color32::from_rgb(17, 20, 24),
                background: egui::Color32::from_rgb(23, 27, 32),
                card: egui::Color32::from_rgb(30, 35, 41),
                muted: egui::Color32::from_rgb(145, 154, 164),
                faint: egui::Color32::from_rgb(103, 113, 124),
            },
            AppTheme::Dark => Self {
                side: egui::Color32::from_rgb(16, 17, 19),
                background: egui::Color32::from_rgb(22, 23, 26),
                card: egui::Color32::from_rgb(28, 30, 34),
                muted: egui::Color32::from_rgb(148, 153, 160),
                faint: egui::Color32::from_rgb(108, 113, 120),
            },
            AppTheme::Light => Self {
                side: egui::Color32::from_rgb(241, 244, 247),
                background: egui::Color32::from_rgb(247, 249, 251),
                card: egui::Color32::from_rgb(255, 255, 255),
                muted: egui::Color32::from_rgb(96, 108, 120),
                faint: egui::Color32::from_rgb(132, 143, 154),
            },
        }
    }
}

fn configure_style(ctx: &egui::Context, theme: AppTheme) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = fs::read("C:\\Windows\\Fonts\\msyh.ttc") {
        let mut data = egui::FontData::from_owned(bytes);
        data.tweak = egui::FontTweak::default();
        fonts
            .font_data
            .insert("microsoft_yahei".into(), data.into());
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(family) = fonts.families.get_mut(&family) {
                family.insert(0, "microsoft_yahei".into());
            }
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    let gold = ACCENT;
    let mut visuals = match theme {
        AppTheme::Graphite | AppTheme::Dark => egui::Visuals::dark(),
        AppTheme::Light => egui::Visuals::light(),
    };
    let (panel, window, extreme, faint, inactive, hovered, active, text) = match theme {
        AppTheme::Graphite => (
            egui::Color32::from_rgb(23, 27, 32),
            egui::Color32::from_rgb(27, 32, 38),
            egui::Color32::from_rgb(18, 22, 26),
            egui::Color32::from_rgb(32, 38, 45),
            egui::Color32::from_rgb(37, 44, 52),
            egui::Color32::from_rgb(45, 54, 64),
            egui::Color32::from_rgb(35, 53, 72),
            egui::Color32::from_rgb(226, 232, 238),
        ),
        AppTheme::Dark => (
            egui::Color32::from_rgb(22, 23, 26),
            egui::Color32::from_rgb(26, 27, 31),
            egui::Color32::from_rgb(17, 18, 21),
            egui::Color32::from_rgb(31, 33, 37),
            egui::Color32::from_rgb(36, 38, 43),
            egui::Color32::from_rgb(45, 48, 54),
            egui::Color32::from_rgb(34, 48, 63),
            egui::Color32::from_rgb(229, 232, 236),
        ),
        AppTheme::Light => (
            egui::Color32::from_rgb(247, 249, 251),
            egui::Color32::from_rgb(255, 255, 255),
            egui::Color32::from_rgb(238, 242, 246),
            egui::Color32::from_rgb(241, 245, 249),
            egui::Color32::from_rgb(235, 240, 245),
            egui::Color32::from_rgb(224, 232, 240),
            egui::Color32::from_rgb(211, 226, 241),
            egui::Color32::from_rgb(32, 39, 46),
        ),
    };
    visuals.panel_fill = panel;
    visuals.window_fill = window;
    visuals.extreme_bg_color = extreme;
    visuals.faint_bg_color = faint;
    visuals.widgets.noninteractive.fg_stroke.color = text;
    visuals.widgets.inactive.fg_stroke.color = text;
    visuals.widgets.inactive.bg_fill = inactive;
    visuals.widgets.inactive.weak_bg_fill = inactive;
    visuals.widgets.hovered.bg_fill = hovered;
    visuals.widgets.hovered.weak_bg_fill = hovered;
    visuals.widgets.hovered.fg_stroke.color = text;
    visuals.widgets.active.bg_fill = active;
    visuals.widgets.active.weak_bg_fill = active;
    visuals.widgets.active.fg_stroke.color = gold;
    visuals.selection.bg_fill = match theme {
        AppTheme::Graphite | AppTheme::Dark => egui::Color32::from_rgb(40, 65, 89),
        AppTheme::Light => egui::Color32::from_rgb(211, 226, 241),
    };
    visuals.selection.stroke.color = gold;
    visuals.hyperlink_color = gold;
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 9.0);
    style.spacing.button_padding = egui::vec2(13.0, 7.0);
    style.spacing.interact_size = egui::vec2(34.0, 30.0);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
    ctx.set_style(style);
}

fn find_desktop() -> Option<PathBuf> {
    if let Some(path) = dirs::desktop_dir() {
        if path.is_dir() {
            return Some(path);
        }
    }
    let profile = dirs::home_dir()?;
    for candidate in [profile.join("Desktop"), profile.join("桌面")] {
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

fn list_desktop_folders(desktop: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for entry in fs::read_dir(desktop)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            folders.push(entry.path());
        }
    }
    Ok(folders)
}
