use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::history::{HistoryEntry, new_backup_dir};

const MANAGED_ICON: &str = ".folder-icon-studio.ico";
static ICON_SERIAL: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct ApplyOutcome {
    pub entry: HistoryEntry,
}

pub fn apply_icon(
    data_dir: &Path,
    folder: &Path,
    icon_source: &Path,
    icon_name: &str,
) -> Result<ApplyOutcome> {
    if !folder.is_dir() {
        bail!("目标文件夹不存在");
    }
    if !icon_source.is_file() {
        bail!("图标文件不存在");
    }
    let folder_name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder.display().to_string());
    let backup_dir = new_backup_dir(data_dir, folder)?;
    let ini_path = folder.join("desktop.ini");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let serial = ICON_SERIAL.fetch_add(1, Ordering::Relaxed);
    let managed_name = format!(".folder-icon-studio-{nonce}-{serial}.ico");
    let managed_icon_path = folder.join(&managed_name);

    let original_folder_attributes = get_attributes(folder).unwrap_or(0);
    let original_ini_attributes = get_attributes(&ini_path);
    let original_ini_backup = if ini_path.is_file() {
        let backup = backup_dir.join("desktop.ini.original");
        fs::copy(&ini_path, &backup).context("无法备份原 desktop.ini")?;
        Some(backup)
    } else {
        None
    };
    let managed_icon_backup = find_managed_icons(folder)
        .into_iter()
        .next()
        .and_then(|previous| {
            let backup = backup_dir.join("previous.ico");
            make_writable(&previous);
            fs::copy(&previous, &backup).ok()?;
            Some(backup)
        });

    let result = (|| -> Result<()> {
        make_writable(&ini_path);
        make_writable(&managed_icon_path);
        fs::copy(icon_source, &managed_icon_path).context("无法复制图标到文件夹")?;
        set_attributes(
            &managed_icon_path,
            FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
        )?;

        let original_text = if ini_path.is_file() {
            decode_ini(&fs::read(&ini_path)?)
        } else {
            String::new()
        };
        let updated = upsert_icon_setting(&original_text, &managed_icon_path);
        fs::write(&ini_path, encode_ini(&updated)).context("无法写入文件夹配置")?;
        set_attributes(&ini_path, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)?;
        set_attributes(folder, original_folder_attributes | FILE_ATTRIBUTE_READONLY)?;
        register_shell_icon(folder, &managed_icon_path);
        for previous in find_managed_icons(folder) {
            if previous != managed_icon_path {
                make_writable(&previous);
                let _ = fs::remove_file(previous);
            }
        }
        notify_folder(folder);
        Ok(())
    })();

    if let Err(error) = result {
        let _ = restore_ini(
            folder,
            &ini_path,
            original_ini_backup.as_deref(),
            original_ini_attributes,
            original_folder_attributes,
        );
        return Err(error);
    }

    Ok(ApplyOutcome {
        entry: HistoryEntry {
            folder: folder.to_path_buf(),
            folder_name,
            icon_name: icon_name.to_string(),
            icon_file: icon_source.to_string_lossy().into_owned(),
            tone: None,
            applied_at: crate::history::timestamp(),
            original_folder_attributes,
            original_ini_attributes: original_ini_attributes,
            original_ini_backup,
            managed_icon_backup,
        },
    })
}

pub fn restore(entry: &HistoryEntry) -> Result<()> {
    let folder = &entry.folder;
    if !folder.is_dir() {
        bail!("文件夹已不存在");
    }
    let ini_path = folder.join("desktop.ini");
    make_writable(&ini_path);
    let result = restore_ini(
        folder,
        &ini_path,
        entry.original_ini_backup.as_deref(),
        entry.original_ini_attributes,
        entry.original_folder_attributes,
    );
    for managed in find_managed_icons(folder) {
        make_writable(&managed);
        let _ = fs::remove_file(managed);
    }
    notify_folder(folder);
    result
}

fn restore_ini(
    folder: &Path,
    ini_path: &Path,
    backup: Option<&Path>,
    original_ini_attributes: Option<u32>,
    original_folder_attributes: u32,
) -> Result<()> {
    if let Some(backup) = backup {
        if backup.is_file() {
            make_writable(ini_path);
            fs::copy(backup, ini_path).context("无法恢复原文件夹配置")?;
            if let Some(attributes) = original_ini_attributes {
                set_attributes(ini_path, attributes)?;
            }
        }
    } else if ini_path.is_file() {
        fs::remove_file(ini_path).context("无法移除已生成的文件夹配置")?;
    }
    let current = get_attributes(folder).unwrap_or(original_folder_attributes);
    let restored = if original_folder_attributes & FILE_ATTRIBUTE_READONLY == 0 {
        current & !FILE_ATTRIBUTE_READONLY
    } else {
        current | FILE_ATTRIBUTE_READONLY
    };
    set_attributes(folder, restored)?;
    Ok(())
}

fn find_managed_icons(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name == MANAGED_ICON
                        || (name.starts_with(".folder-icon-studio-") && name.ends_with(".ico"))
                })
        })
        .collect()
}

fn upsert_icon_setting(original: &str, icon_path: &Path) -> String {
    let mut lines: Vec<String> = original.lines().map(str::to_string).collect();
    let mut shell_section = None;
    let mut insert_at = None;
    for index in 0..lines.len() {
        let trimmed = lines[index].trim().to_string();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if shell_section.is_some() {
                break;
            }
            if trimmed.eq_ignore_ascii_case("[.ShellClassInfo]") {
                shell_section = Some(index);
                insert_at = Some(index + 1);
            }
        } else if shell_section.is_some() {
            let key = trimmed.split('=').next().unwrap_or("").trim();
            if matches_ignore_case(key, &["IconResource", "IconFile", "IconIndex"]) {
                lines[index].clear();
            }
        }
    }

    let value = icon_path.to_string_lossy().replace('/', "\\");
    let setting = format!("IconResource={value},0");
    if let Some(position) = insert_at {
        lines.insert(position, setting);
    } else {
        if !lines.is_empty() && !lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[.ShellClassInfo]".into());
        lines.push(setting);
    }
    let mut output = lines.join("\r\n");
    if !output.ends_with("\r\n") {
        output.push_str("\r\n");
    }
    output
}

fn matches_ignore_case(value: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|candidate| value.eq_ignore_ascii_case(candidate))
}

fn decode_ini(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => decode_ansi(bytes),
    }
}

fn encode_ini(text: &str) -> Vec<u8> {
    let mut output = vec![0xff, 0xfe];
    for unit in text.encode_utf16() {
        output.extend_from_slice(&unit.to_le_bytes());
    }
    output
}

#[cfg(windows)]
fn decode_ansi(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_ACP, MB_PRECOMPOSED, MultiByteToWideChar};
    if bytes.is_empty() {
        return String::new();
    }
    unsafe {
        let length = MultiByteToWideChar(CP_ACP, MB_PRECOMPOSED, bytes, None);
        if length <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut wide = vec![0_u16; length as usize];
        let written = MultiByteToWideChar(CP_ACP, MB_PRECOMPOSED, bytes, Some(&mut wide));
        if written <= 0 {
            String::from_utf8_lossy(bytes).into_owned()
        } else {
            String::from_utf16_lossy(&wide[..written as usize])
        }
    }
}

#[cfg(not(windows))]
fn decode_ansi(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(windows)]
const FILE_ATTRIBUTE_READONLY: u32 = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY.0;
#[cfg(windows)]
const FILE_ATTRIBUTE_HIDDEN: u32 = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN.0;
#[cfg(windows)]
const FILE_ATTRIBUTE_SYSTEM: u32 = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM.0;

#[cfg(not(windows))]
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
#[cfg(not(windows))]
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
#[cfg(not(windows))]
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;

#[cfg(windows)]
fn get_attributes(path: &Path) -> Option<u32> {
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    let wide = to_wide(path);
    let attributes = unsafe { GetFileAttributesW(windows::core::PCWSTR(wide.as_ptr())) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        None
    } else {
        Some(attributes)
    }
}

#[cfg(not(windows))]
fn get_attributes(path: &Path) -> Option<u32> {
    let metadata = fs::metadata(path).ok()?;
    Some(if metadata.permissions().readonly() {
        1
    } else {
        0
    })
}

#[cfg(windows)]
fn set_attributes(path: &Path, attributes: u32) -> Result<()> {
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
    let wide = to_wide(path);
    unsafe {
        SetFileAttributesW(
            windows::core::PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(attributes),
        )
    }
    .map_err(|error| anyhow::anyhow!("无法设置 {} 的属性：{error}", path.display()))
}

#[cfg(not(windows))]
fn set_attributes(path: &Path, attributes: u32) -> Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_readonly(attributes & FILE_ATTRIBUTE_READONLY != 0);
    fs::set_permissions(path, permissions)?;
    Ok(())
}

fn make_writable(path: &Path) {
    if path.exists() {
        let _ = set_attributes(path, FILE_ATTRIBUTE_NORMAL);
    }
}

#[cfg(windows)]
const FILE_ATTRIBUTE_NORMAL: u32 = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL.0;
#[cfg(not(windows))]
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

#[cfg(windows)]
fn register_shell_icon(folder: &Path, icon: &Path) {
    use windows::Win32::UI::Shell::{
        FCS_FORCEWRITE, FCSM_ICONFILE, SHFOLDERCUSTOMSETTINGS, SHGetSetFolderCustomSettings,
    };
    use windows::core::PWSTR;
    let folder_wide = to_wide(folder);
    let mut icon_wide = to_wide(icon);
    let settings = SHFOLDERCUSTOMSETTINGS {
        dwSize: std::mem::size_of::<SHFOLDERCUSTOMSETTINGS>() as u32,
        dwMask: FCSM_ICONFILE,
        pszIconFile: PWSTR(icon_wide.as_mut_ptr()),
        cchIconFile: 0,
        iIconIndex: 0,
        ..Default::default()
    };
    unsafe {
        let _ = SHGetSetFolderCustomSettings(
            &settings as *const _ as *mut _,
            windows::core::PCWSTR(folder_wide.as_ptr()),
            FCS_FORCEWRITE,
        );
    }
}

#[cfg(not(windows))]
fn register_shell_icon(_folder: &Path, _icon: &Path) {}

#[cfg(windows)]
fn notify_folder(folder: &Path) {
    use windows::Win32::UI::Shell::{
        SHCNE_ASSOCCHANGED, SHCNE_ATTRIBUTES, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT,
        SHCNF_PATHW, SHChangeNotify,
    };
    let wide = to_wide(folder);
    for event in [SHCNE_UPDATEITEM, SHCNE_ATTRIBUTES] {
        unsafe {
            SHChangeNotify(
                event,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                Some(wide.as_ptr() as *const core::ffi::c_void),
                None,
            );
        }
    }
    if let Some(parent) = folder.parent() {
        let wide = to_wide(parent);
        for event in [SHCNE_UPDATEITEM, SHCNE_UPDATEDIR] {
            unsafe {
                SHChangeNotify(
                    event,
                    SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                    Some(wide.as_ptr() as *const core::ffi::c_void),
                    None,
                );
            }
        }
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_FLUSHNOWAIT, None, None);
    }
    refresh_explorer_windows(folder);
}

#[cfg(windows)]
fn refresh_explorer_windows(folder: &Path) {
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{IShellWindows, ShellWindows};
    use windows::core::{Interface, VARIANT};
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> windows::core::Result<()> {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let count = windows.Count()?;
            let target = folder.to_string_lossy().replace('/', "\\").to_lowercase();
            for index in 0..count {
                let Ok(dispatch) = windows.Item(&VARIANT::from(index)) else {
                    continue;
                };
                let Ok(browser) = dispatch.cast::<windows::Win32::UI::Shell::IWebBrowser2>() else {
                    continue;
                };
                if let Ok(location) = browser.LocationURL() {
                    let location = location.to_string();
                    let decoded = url_file_path(&location).unwrap_or_default().to_lowercase();
                    if decoded == target || target.starts_with(&(decoded + "\\")) {
                        let _ = browser.Refresh();
                    }
                }
            }
            Ok(())
        })();
        let _ = result;
        if initialized {
            CoUninitialize();
        }
    }
}

#[cfg(windows)]
fn url_file_path(url: &str) -> Option<String> {
    let url = url.strip_prefix("file:///")?;
    let mut output = Vec::new();
    let bytes = url.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            output.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            let c = url[index..].chars().next()?;
            let mut buffer = [0_u8; 4];
            output.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
            index += c.len_utf8();
        }
    }
    Some(String::from_utf8_lossy(&output).replace('/', "\\"))
}

#[cfg(not(windows))]
fn notify_folder(_folder: &Path) {}

#[cfg(windows)]
fn to_wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(all(test, windows))]
fn shell_icon_location(folder: &Path) -> Option<(String, i32)> {
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICONLOCATION, SHGetFileInfoW};
    let wide = to_wide(folder);
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICONLOCATION,
        )
    };
    if result == 0 {
        return None;
    }
    let length = info
        .szDisplayName
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(info.szDisplayName.len());
    Some((
        String::from_utf16_lossy(&info.szDisplayName[..length]),
        info.iIcon,
    ))
}

#[cfg(all(test, not(windows)))]
fn shell_icon_location(_folder: &Path) -> Option<(String, i32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, apply_icon, decode_ini, find_managed_icons,
        get_attributes, restore, set_attributes, shell_icon_location,
    };
    use crate::catalog::{Catalog, key};
    use crate::history;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn apply_and_restore_preserve_existing_configuration() {
        let data_dir = temp_path("data");
        let folder = temp_path("folder");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&folder).unwrap();
        let original = b"[.ShellClassInfo]\r\nInfoTip=KeepMe\r\n";
        let ini = folder.join("desktop.ini");
        fs::write(&ini, original).unwrap();
        set_attributes(&ini, FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).unwrap();
        let original_folder_attributes = get_attributes(&folder).unwrap();
        let original_ini_attributes = get_attributes(&ini).unwrap();

        let catalog = Catalog::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("icon-data"))
            .expect("catalog");
        let icon = catalog
            .icons
            .iter()
            .find(|icon| key(&icon.name) == "rust")
            .or_else(|| catalog.icons.first())
            .expect("at least one icon")
            .file
            .clone();
        let outcome = apply_icon(&data_dir, &folder, &icon, "test").unwrap();
        assert_eq!(find_managed_icons(&folder).len(), 1);
        let changed = fs::read(&ini).unwrap();
        let text = String::from_utf16_lossy(
            &changed[2..]
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>(),
        );
        assert!(text.contains("InfoTip=KeepMe"));
        assert!(text.contains("IconResource="));

        restore(&outcome.entry).unwrap();
        assert!(find_managed_icons(&folder).is_empty());
        assert_eq!(fs::read(&ini).unwrap(), original);
        assert_eq!(get_attributes(&ini).unwrap(), original_ini_attributes);
        assert_eq!(get_attributes(&folder).unwrap(), original_folder_attributes);
        let _ = history::load(&data_dir);
        let _ = fs::remove_dir_all(folder);
        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn repeated_apply_uses_new_icon_paths() {
        let data_dir = temp_path("repeat-data");
        let folder = temp_path("repeat-folder");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&folder).unwrap();
        let catalog = Catalog::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("icon-data"))
            .expect("catalog");
        if catalog.icons.len() < 2 {
            return;
        }
        let first = apply_icon(&data_dir, &folder, &catalog.icons[0].file, "first").unwrap();
        let first_ini = decode_ini(&fs::read(folder.join("desktop.ini")).unwrap());
        let first_icons = find_managed_icons(&folder);
        assert_eq!(first_icons.len(), 1);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let shell_first = shell_icon_location(&folder);
        let second = apply_icon(&data_dir, &folder, &catalog.icons[1].file, "second").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
        let shell_second = shell_icon_location(&folder);
        eprintln!("SHELL_ICON_INDEX {shell_first:?} -> {shell_second:?}");
        let second_ini = decode_ini(&fs::read(folder.join("desktop.ini")).unwrap());
        assert_ne!(first_ini, second_ini);
        assert!(find_managed_icons(&folder).len() >= 1);
        assert_ne!(first.entry.icon_file, second.entry.icon_file);
        restore(&second.entry).unwrap();
        let _ = restore(&first.entry);
        let _ = fs::remove_dir_all(folder);
        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn restore_removes_generated_configuration_when_none_existed() {
        let data_dir = temp_path("new-data");
        let folder = temp_path("new-folder");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&folder).unwrap();
        let catalog = Catalog::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("icon-data"))
            .expect("catalog");
        let icon = catalog.icons.first().expect("icon").file.clone();
        let outcome = apply_icon(&data_dir, &folder, &icon, "test").unwrap();
        assert!(folder.join("desktop.ini").exists());
        restore(&outcome.entry).unwrap();
        assert!(!folder.join("desktop.ini").exists());
        let _ = fs::remove_dir_all(folder);
        let _ = fs::remove_dir_all(data_dir);
    }

    fn temp_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("folder-icon-studio-{label}-{nonce}"))
    }
}
