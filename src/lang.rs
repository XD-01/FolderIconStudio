use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Zh,
    En,
}

impl Language {
    pub fn toggle(self) -> Self {
        match self {
            Self::Zh => Self::En,
            Self::En => Self::Zh,
        }
    }

    pub fn switch_label(self) -> &'static str {
        match self {
            Self::Zh => "EN",
            Self::En => "中文",
        }
    }
}

pub fn tr(language: Language, zh: &'static str, en: &'static str) -> &'static str {
    match language {
        Language::Zh => zh,
        Language::En => en,
    }
}

pub fn category_label(language: Language, category: &str) -> String {
    if language == Language::Zh {
        return category.to_string();
    }
    const CATEGORIES: &[(&str, &str)] = &[
        ("activities", "Activities"),
        ("ai", "AI"),
        ("applications", "Applications"),
        ("archive-backup", "Archives & backup"),
        ("brands", "Brands"),
        ("cloud", "Cloud"),
        ("communication", "Communication"),
        ("design", "Design"),
        ("development", "Development"),
        ("download-transfer", "Downloads & transfer"),
        ("education", "Education"),
        ("entertainment", "Entertainment"),
        ("finance", "Finance"),
        ("gaming", "Gaming"),
        ("generic", "Generic"),
        ("hardware", "Hardware"),
        ("marketplaces", "Marketplaces"),
        ("media", "Media"),
        ("operating-systems", "Operating systems"),
        ("personalization", "Personalization"),
        ("productivity", "Productivity"),
        ("security-privacy", "Security & privacy"),
        ("system-tools", "System tools"),
        ("web", "Web"),
        ("custom", "Custom"),
    ];
    CATEGORIES
        .iter()
        .find(|(key, _)| *key == category)
        .map(|(_, label)| (*label).to_string())
        .unwrap_or_else(|| category.to_string())
}

pub fn localize(language: Language, text: &str) -> String {
    if language == Language::Zh {
        return text.to_string();
    }
    const PHRASES: &[(&str, &str)] = &[
        ("正在检查图标库更新", "Checking icon library updates"),
        (
            "更新检查失败，继续使用离线图标库",
            "Update check failed; continuing with the offline library",
        ),
        (
            "版本检查失败，继续使用下载源",
            "Version check failed; continuing with the download source",
        ),
        ("图标库已是最新", "Icon library is up to date"),
        ("正在校验并解压图标", "Verifying and extracting icons"),
        (
            "正在下载完整离线图标库",
            "Downloading the complete offline icon library",
        ),
        ("图标库已更新，共", "Icon library updated:"),
        ("个图标", "icons"),
        (
            "无法连接图标库更新服务",
            "Cannot connect to the icon update service",
        ),
        ("更新服务返回错误", "The update service returned an error"),
        (
            "更新版本信息解析失败",
            "Failed to parse update version information",
        ),
        ("更新版本信息无效", "Invalid update version information"),
        (
            "下载的图标库内容不完整",
            "Downloaded icon library is incomplete",
        ),
        ("无法替换旧图标库", "Cannot replace the old icon library"),
        ("无法启用新图标库", "Cannot enable the new icon library"),
        ("无法下载图标库", "Cannot download the icon library"),
        (
            "图标库下载地址返回错误",
            "The icon download URL returned an error",
        ),
        (
            "无法创建图标库下载文件",
            "Cannot create the icon download file",
        ),
        ("图标库下载中断", "Icon download interrupted"),
        ("无法保存图标库压缩包", "Cannot save the icon archive"),
        ("图标库压缩包无法读取", "Cannot read the icon archive"),
        ("图标库文件数量异常", "Invalid icon archive file count"),
        ("压缩包内文件过大", "File inside the archive is too large"),
        (
            "解压后的图标库超过安全限制",
            "Extracted icon library exceeds the safety limit",
        ),
        ("图标库压缩包提前结束", "Icon archive ended unexpectedly"),
        ("图标索引解析失败", "Failed to parse icon index"),
        ("目标文件夹不存在", "Target folder does not exist"),
        ("图标文件不存在", "Icon file does not exist"),
        (
            "无法备份原 desktop.ini",
            "Cannot back up the original desktop.ini",
        ),
        (
            "无法复制图标到文件夹",
            "Cannot copy the icon into the folder",
        ),
        ("无法写入文件夹配置", "Cannot write folder configuration"),
        ("文件夹已不存在", "Folder no longer exists"),
        (
            "无法恢复原文件夹配置",
            "Cannot restore the original folder configuration",
        ),
        (
            "无法移除已生成的文件夹配置",
            "Cannot remove the generated folder configuration",
        ),
        ("无法保存恢复记录", "Cannot save restore history"),
        ("无法保存界面设置", "Cannot save appearance settings"),
        ("无法保存图标选择记忆", "Cannot save icon choice memory"),
        ("图标索引已失效", "Icon index is no longer valid"),
        ("无法解码图标", "Cannot decode icon"),
        ("发现", "Found"),
        ("个文件夹", "folders"),
        ("正在恢复文件夹", "Restoring folders"),
        ("没有需要替换的项目", "Nothing new to apply"),
    ];
    let mut output = text.to_string();
    for (zh, en) in PHRASES {
        output = output.replace(zh, en);
    }
    output
}
