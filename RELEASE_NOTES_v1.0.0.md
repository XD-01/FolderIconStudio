# Folder Icon Studio v1.0.0

发布日期：2026-12-16

## 中文发布说明

Folder Icon Studio 首个正式版本。基于 Rust 与 egui 构建，可根据桌面文件夹名称、可执行文件、清单文件、扩展名及模糊匹配推荐图标，并支持逐个更换、批量应用和恢复。

### 新功能

- 智能推荐：综合名称、程序文件、项目清单、目录内容和历史选择进行匹配。
- 图标浏览：支持搜索、分类筛选、深色/浅色筛选及本地 ICO/PNG 导入。
- 便捷应用：双击图标立即应用；单击选中后再次点击该图标也可直接应用，无需“应用更改”按钮。
- 批量处理：支持全选、全选推荐、一键替换，以及批量生成并应用深色或浅色图标。
- 恢复管理：保存原桌面配置和恢复记录，可按文件夹恢复，也可全部恢复。
- 中英文界面：可随时切换，窗口标题、界面文字和分类名称同步切换，语言选择自动保存。
- 主题外观：提供石墨深色、中性深色和浅色主题；原生 Windows 标题栏的背景、文字和边框随主题同步。
- 紧凑选择窗口：默认 592×396，每页 42 个图标，支持调整大小和分页。
- 便携数据：设置、历史、导入图标、生成变体和备份保存在程序旁的 `icon-data` 目录。

### 修复与改进

- 每次应用生成唯一图标文件名，避免重复覆盖同一 ICO 路径时资源管理器继续显示旧缓存。
- 写入 `desktop.ini`、文件夹只读属性及 Shell 自定义设置，并发送变更通知、刷新已打开的资源管理器窗口。
- 所有桌面文件夹均可手动指定图标；未获得高置信度匹配时也可通过“更换”自由选择。
- 优化名称模糊匹配、中文别名、搜索相关度和上次选择记忆。

### 下载与使用

1. 下载并解压 `FolderIconStudio.zip`。
2. 运行 `FolderIconStudio.exe`。
3. 点击文件夹右侧“更换”，双击所需图标即可应用。

压缩包包含可执行文件、完整离线图标库和应用源码。图标库缺失时，程序也可从公开的 Folder-Ico 仓库下载。

### 校验信息

- 文件：`FolderIconStudio.zip`
- 大小：66,781,100 字节（约 63.69 MiB）
- SHA-256：`E01A3F2B8FC03B2BF640F34144FCA53F0464A358222653BC39DC3E3C7B8C7F73`
- 源码提交：`d90545b717018c8a44dd205aaf18a202e2560c0b`
- 测试：10 项测试全部通过
- 运行环境：Windows 10/11 x64

本版本未进行代码签名，首次运行时 Windows 可能显示发布者未知或 SmartScreen 提示。

### 图标素材许可

应用源码采用 MIT 许可证。图标素材来自 [Folder-Ico](https://github.com/icon11-community/Folder-Ico) 与 [Folder11](https://github.com/icon11-community/Folder11)；其中可能包含商标、注册商标或品牌标志。根据上游说明，图标仅限个人用途，其他用途需取得相应权利人许可。

---

## English Release Notes

### Highlights

- Smart recommendations based on folder names, executables, manifests, extensions, fuzzy matching, and previous choices.
- Searchable icon browser with category and light/dark-tone filters plus local ICO/PNG import.
- Apply immediately by double-clicking an icon, or click an already selected icon again; no separate “Apply changes” step.
- Batch selection, one-click replacement, and batch dark/light variant generation.
- Per-folder and full restore history with original desktop configuration backups.
- English and Simplified Chinese UI, including the window title and category names; preferences are saved.
- Graphite dark, neutral dark, and light themes with a synchronized native Windows title bar.
- Compact 592×396 icon picker with 42 icons per page, resizing, and pagination.
- Portable `icon-data` directory for settings, history, imported icons, generated variants, and backups.

### Fixes

- Unique icon filenames on every apply reduce stale Shell icon-cache behavior when replacing the same folder repeatedly.
- Writes `desktop.ini`, folder attributes, and Shell custom settings, then sends change notifications and refreshes open Explorer windows.
- Every folder can be customized even without a high-confidence recommendation.
- Improved fuzzy matching, Chinese aliases, search relevance, and remembered selections.

### Package

`FolderIconStudio.zip` contains the executable, the complete offline icon library, and application source code. If the library is absent, the application can download it from the public Folder-Ico repository.

- SHA-256: `E01A3F2B8FC03B2BF640F34144FCA53F0464A358222653BC39DC3E3C7B8C7F73`
- Source commit: `d90545b717018c8a44dd205aaf18a202e2560c0b`
- Tests: 10 passed
- Requirements: Windows 10/11 x64

This build is not code-signed, so Windows may show an unknown-publisher or SmartScreen prompt on first launch.

### Third-party artwork

Application source code is MIT-licensed. Icons come from [Folder-Ico](https://github.com/icon11-community/Folder-Ico) and [Folder11](https://github.com/icon11-community/Folder11) and may contain trademarks or branded logos. Under the upstream terms, artwork is for personal use only; other uses require permission from the respective rights holders.
