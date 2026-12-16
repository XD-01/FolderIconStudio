use anyhow::{Context, Result, bail};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const COMMIT_URL: &str = "https://api.github.com/repos/icon11-community/Folder-Ico/commits/main";
const ZIP_URL: &str = "https://codeload.github.com/icon11-community/Folder-Ico/zip/refs/heads/main";

#[derive(Debug, Clone)]
pub struct UpdateProgress {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Deserialize)]
struct CommitResponse {
    sha: String,
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("FolderIconStudio/1.0")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .build()?)
}

pub fn stored_commit(data_dir: &Path) -> Option<String> {
    fs::read_to_string(data_dir.join("library").join(".source-commit"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn remote_commit() -> Result<String> {
    let response = client()?
        .get(COMMIT_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .context("无法连接图标库更新服务")?
        .error_for_status()
        .context("更新服务返回错误")?;
    let commit: CommitResponse = response.json().context("更新版本信息解析失败")?;
    if commit.sha.len() < 7 {
        bail!("更新版本信息无效");
    }
    Ok(commit.sha)
}

pub fn update(
    data_dir: &Path,
    force: bool,
    mut progress: impl FnMut(UpdateProgress),
) -> Result<bool> {
    let library = data_dir.join("library");
    let ready = library.join("Folder11.json").is_file() && library.join("ico").is_dir();
    progress(UpdateProgress {
        stage: "正在检查图标库更新".into(),
        done: 0,
        total: 0,
    });

    let remote = match remote_commit() {
        Ok(sha) => Some(sha),
        Err(error) if ready && !force => {
            progress(UpdateProgress {
                stage: format!("更新检查失败，继续使用离线图标库：{error}"),
                done: 0,
                total: 0,
            });
            return Ok(false);
        }
        Err(error) => {
            progress(UpdateProgress {
                stage: format!("版本检查失败，继续使用下载源：{error}"),
                done: 0,
                total: 0,
            });
            None
        }
    };

    if !force && ready {
        if let Some(sha) = &remote {
            if stored_commit(data_dir).as_deref() == Some(sha.as_str()) {
                progress(UpdateProgress {
                    stage: "图标库已是最新".into(),
                    done: 1,
                    total: 1,
                });
                return Ok(false);
            }
        }
    }

    fs::create_dir_all(data_dir)?;
    let archive_path = data_dir.join("folder-ico-main.zip");
    download_zip(&archive_path, &mut progress)?;
    progress(UpdateProgress {
        stage: "正在校验并解压图标".into(),
        done: 0,
        total: 0,
    });

    let staging = data_dir.join("library-new");
    let old = data_dir.join("library-old");
    remove_path(&staging)?;
    fs::create_dir_all(&staging)?;

    if let Err(error) = extract_zip(&archive_path, &staging) {
        remove_path(&staging)?;
        let _ = fs::remove_file(&archive_path);
        return Err(error);
    }
    if !staging.join("Folder11.json").is_file() || !staging.join("ico").is_dir() {
        remove_path(&staging)?;
        bail!("下载的图标库内容不完整");
    }

    remove_path(&old)?;
    let mut swapped_old = false;
    if library.exists() {
        fs::rename(&library, &old).context("无法替换旧图标库")?;
        swapped_old = true;
    }
    if let Err(error) = fs::rename(&staging, &library) {
        if swapped_old {
            let _ = fs::rename(&old, &library);
        }
        return Err(error).context("无法启用新图标库");
    }
    if let Some(sha) = remote {
        let _ = fs::write(library.join(".source-commit"), sha);
    }
    remove_path(&old)?;
    let _ = fs::remove_file(&archive_path);

    let count = fs::read_dir(library.join("ico"))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("ico"))
                })
                .count()
        })
        .unwrap_or(0);
    progress(UpdateProgress {
        stage: format!("图标库已更新，共 {count} 个图标"),
        done: 1,
        total: 1,
    });
    Ok(true)
}

fn download_zip(archive_path: &Path, progress: &mut impl FnMut(UpdateProgress)) -> Result<()> {
    let mut response = client()?
        .get(ZIP_URL)
        .send()
        .context("无法下载图标库")?
        .error_for_status()
        .context("图标库下载地址返回错误")?;
    let total = response.content_length().unwrap_or(0);
    let temp = archive_path.with_extension("zip.download");
    let mut file = File::create(&temp).context("无法创建图标库下载文件")?;
    let mut buffer = [0_u8; 64 * 1024];
    let mut done = 0_u64;
    loop {
        let read = response.read(&mut buffer).context("图标库下载中断")?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        done += read as u64;
        progress(UpdateProgress {
            stage: "正在下载完整离线图标库".into(),
            done,
            total,
        });
    }
    file.flush()?;
    drop(file);
    fs::rename(&temp, archive_path).context("无法保存图标库压缩包")?;
    Ok(())
}

fn safe_relative_path(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let mut components = path.components();
    let root = components.next()?;
    if !matches!(root, Component::Normal(_)) {
        return None;
    }
    let mut relative = PathBuf::new();
    let mut count = 0;
    for component in components {
        match component {
            Component::Normal(part) => {
                relative.push(part);
                count += 1;
            }
            _ => return None,
        }
    }
    if count == 0 {
        return None;
    }
    let allowed = relative == Path::new("Folder11.json")
        || relative.starts_with("ico")
        || relative.starts_with("metadata");
    allowed.then_some(relative)
}

fn extract_zip(archive_path: &Path, destination: &Path) -> Result<()> {
    let file = File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file).context("图标库压缩包无法读取")?;
    if archive.len() > 10_000 {
        bail!("图标库文件数量异常");
    }
    let mut total_bytes = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let Some(relative) = entry.enclosed_name().and_then(|_| {
            let name = entry.name().replace('\\', "/");
            safe_relative_path(&name)
        }) else {
            continue;
        };
        if entry.size() > 32 * 1024 * 1024 {
            bail!("压缩包内文件过大");
        }
        total_bytes += entry.size();
        if total_bytes > 1024 * 1024 * 1024 {
            bail!("解压后的图标库超过安全限制");
        }
        let output_path = destination.join(relative);
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::create(&output_path)?;
        let mut buffer = [0_u8; 64 * 1024];
        let mut remaining = entry.size();
        loop {
            let limit = buffer.len().min(remaining as usize);
            if limit == 0 {
                break;
            }
            let read = entry.read(&mut buffer[..limit])?;
            if read == 0 {
                bail!("图标库压缩包提前结束");
            }
            output.write_all(&buffer[..read])?;
            remaining = remaining.saturating_sub(read as u64);
        }
    }
    Ok(())
}

fn remove_path(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    if path.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}
