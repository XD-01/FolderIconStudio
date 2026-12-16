# Folder Icon Studio

[English](#english) · [简体中文](#简体中文)

A Windows desktop folder icon customizer built with Rust and egui. It scans top-level desktop folders, recommends icons from folder names and content, and applies them without replacing the folder itself.

## English

### Features

- Content-aware recommendations using folder names, executables, manifests, extensions, and fuzzy matching.
- Searchable icon browser with category and light/dark-tone filters.
- One-click batch replacement and per-folder customization.
- Double-click an icon to apply immediately; clicking an already selected icon also applies it.
- Local ICO/PNG import and per-folder restore history.
- Graphite dark, neutral dark, and light themes with a synchronized native title bar.
- English and Simplified Chinese, saved between launches.
- Portable data directory next to the executable.

### Build

Requirements: Windows 10/11, Rust 1.85 or newer, and the MSVC build tools.

```powershell
cargo build --release
```

The executable is written to `target/release/folder-icon-studio.exe`.

For a fully portable package, place the executable in a folder containing:

```text
FolderIconStudio.exe
icon-data/
  library/
    Folder11.json
    ico/
    metadata/
```

If the library is missing, the application downloads the public Folder-Ico library on first launch. Personal settings, history, imported icons, generated tone variants, and backups stay in `icon-data` and are excluded from Git.

### Tests

```powershell
cargo test
```

### Icon library and trademarks

The bundled/recommended icon artwork comes from [icon11-community/Folder-Ico](https://github.com/icon11-community/Folder-Ico) and [Folder11](https://github.com/icon11-community/Folder11). According to the upstream README, the artwork may contain trademarks or branded logos and is permitted for **personal purposes only**; other use requires permission from the respective rights holder. This repository's source-code license does not relicense that artwork or those trademarks.

### License

The application source code is released under the MIT License. See [LICENSE](LICENSE). Third-party icon artwork remains subject to the upstream terms above.

## 简体中文

### 功能

- 根据文件夹名称、可执行文件、清单、扩展名和模糊匹配智能推荐图标。
- 支持搜索、分类和明暗筛选的图标库。
- 批量替换，也可单独自定义每个文件夹。
- 双击图标立即应用；再次点击已选中的图标也会立即应用。
- 可导入本地 ICO/PNG，可按文件夹恢复原图标。
- 石墨深色、中性深色和浅色主题，原生标题栏与界面同步。
- 中英文切换，选择会保存并在下次启动时恢复。
- 数据保存在程序旁的便携目录。

### 编译

要求 Windows 10/11、Rust 1.85 或更新版本，以及 MSVC 生成工具。

```powershell
cargo build --release
```

生成文件位于 `target/release/folder-icon-studio.exe`。

便携版目录结构：

```text
FolderIconStudio.exe
icon-data/
  library/
    Folder11.json
    ico/
    metadata/
```

图标库缺失时，程序会在首次启动时下载公开的 Folder-Ico 图标库。个人设置、恢复记录、导入图标、明暗变体和备份均保存在 `icon-data`，不会提交到 Git。

### 测试

```powershell
cargo test
```

### 图标库与商标

图标素材来自 [icon11-community/Folder-Ico](https://github.com/icon11-community/Folder-Ico) 和 [Folder11](https://github.com/icon11-community/Folder11)。根据上游 README，素材可能包含商标、注册商标或品牌标志，**仅限个人用途**；其他用途需取得相应权利人的许可。本项目源代码许可证不改变图标素材及商标的上游使用条件。

### 许可证

应用源代码采用 MIT 许可证，详见 [LICENSE](LICENSE)。第三方图标素材仍受上述上游条款约束。
