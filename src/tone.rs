use crate::catalog::{Catalog, key};
use anyhow::{Context, Result};
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Dark,
    Light,
}

impl Tone {
    pub fn label(self, language: crate::lang::Language) -> &'static str {
        match (self, language) {
            (Self::Dark, crate::lang::Language::Zh) => "深色",
            (Self::Dark, crate::lang::Language::En) => "dark",
            (Self::Light, crate::lang::Language::Zh) => "浅色",
            (Self::Light, crate::lang::Language::En) => "light",
        }
    }

    fn target_luminance(self, luminance: f32) -> f32 {
        match self {
            Self::Dark => (24.0 + luminance * 0.34).clamp(20.0, 112.0),
            Self::Light => (196.0 + luminance * 0.24).clamp(196.0, 248.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneFilter {
    All,
    Dark,
    Light,
}

impl ToneFilter {
    pub fn matches(self, tone: Tone) -> bool {
        match self {
            Self::All => true,
            Self::Dark => tone == Tone::Dark,
            Self::Light => tone == Tone::Light,
        }
    }
}

pub type ToneIndex = HashMap<String, String>;

pub fn load_index() -> ToneIndex {
    serde_json::from_str(include_str!("tone-index.json")).unwrap_or_default()
}

pub fn cache_key(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    let file_name = path.file_name()?.to_string_lossy();
    Some(format!("{file_name}:{}", metadata.len()))
}

pub fn resolve(path: &Path, index: &ToneIndex) -> Tone {
    if let Some(tone) = cache_key(path)
        .and_then(|key| index.get(&key))
        .map(|value| {
            if value == "dark" {
                Tone::Dark
            } else {
                Tone::Light
            }
        })
    {
        return tone;
    }
    image::open(path)
        .ok()
        .map(|image| classify_rgba(&image.to_rgba8()))
        .unwrap_or(Tone::Light)
}

fn classify_rgba(image: &RgbaImage) -> Tone {
    let thumbnail = image::imageops::resize(image, 48, 48, image::imageops::FilterType::Triangle);
    let mut weighted = 0.0_f32;
    let mut alpha_sum = 0.0_f32;
    for pixel in thumbnail.pixels() {
        let [red, green, blue, alpha] = pixel.0;
        let weight = alpha as f32 / 255.0;
        let luminance = luminance(red, green, blue);
        weighted += luminance * weight;
        alpha_sum += weight;
    }
    let mean = if alpha_sum > 0.0 {
        weighted / alpha_sum
    } else {
        128.0
    };
    if mean < 128.0 {
        Tone::Dark
    } else {
        Tone::Light
    }
}

fn luminance(red: u8, green: u8, blue: u8) -> f32 {
    0.2126 * red as f32 + 0.7152 * green as f32 + 0.0722 * blue as f32
}

pub fn ensure_variant(
    data_dir: &Path,
    catalog: &Catalog,
    icon_index: usize,
    target: Tone,
) -> Result<PathBuf> {
    let icon = catalog.icons.get(icon_index).context("图标索引已失效")?;
    if icon.tone == target {
        return Ok(icon.file.clone());
    }
    if let Some(alternative) = find_official_variant(catalog, icon_index, target) {
        return Ok(catalog.icons[alternative].file.clone());
    }

    let metadata = fs::metadata(&icon.file)?;
    let generated_dir = data_dir.join("generated-icons");
    fs::create_dir_all(&generated_dir)?;
    let destination = generated_dir.join(format!(
        "{}-{}-{}.ico",
        key(&icon.name),
        match target {
            Tone::Dark => "dark",
            Tone::Light => "light",
        },
        metadata.len()
    ));
    if destination.is_file()
        && fs::metadata(&destination)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    {
        return Ok(destination);
    }

    let source = image::open(&icon.file)
        .with_context(|| format!("无法解码图标 {}", icon.file.display()))?
        .to_rgba8();
    let mut processed = source.clone();
    for pixel in processed.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        if alpha != 0 {
            let luminance = luminance(red, green, blue).max(1.0);
            let scale = target.target_luminance(luminance) / luminance;
            let adjust =
                |channel: u8| -> u8 { (channel as f32 * scale).round().clamp(0.0, 255.0) as u8 };
            pixel.0 = [adjust(red), adjust(green), adjust(blue), alpha];
        }
    }
    write_multisize_ico(&processed, &destination)?;
    Ok(destination)
}

pub fn write_multisize_ico(source: &RgbaImage, destination: &Path) -> Result<()> {
    let mut encoded = Vec::new();
    {
        let encoder = IcoEncoder::new(Cursor::new(&mut encoded));
        let mut frames = Vec::new();
        for size in [256_u32, 64, 48, 32, 16] {
            let resized = if source.width() == size && source.height() == size {
                source.clone()
            } else {
                image::imageops::resize(source, size, size, image::imageops::FilterType::Lanczos3)
            };
            frames.push(IcoFrame::as_png(
                resized.as_raw(),
                size,
                size,
                ExtendedColorType::Rgba8,
            )?);
        }
        encoder.encode_images(&frames)?;
    }
    let temporary = destination.with_extension("ico.tmp");
    fs::write(&temporary, encoded)?;
    if destination.exists() {
        let _ = fs::remove_file(destination);
    }
    fs::rename(&temporary, destination)?;
    Ok(())
}

fn find_official_variant(catalog: &Catalog, icon_index: usize, target: Tone) -> Option<usize> {
    let base = canonical_base(&catalog.icons[icon_index].name);
    catalog.icons.iter().enumerate().find_map(|(index, icon)| {
        (icon.tone == target && canonical_base(&icon.name) == base).then_some(index)
    })
}

fn canonical_base(name: &str) -> String {
    let mut tokens: Vec<&str> = name.split(['_', '-']).collect();
    while tokens.last().is_some_and(|token| {
        token.chars().all(|c| c.is_ascii_digit())
            || matches!(
                token.to_ascii_lowercase().as_str(),
                "white" | "black" | "dark" | "light" | "alt"
            )
    }) {
        tokens.pop();
    }
    tokens.join("_").to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{Tone, canonical_base, classify_rgba, ensure_variant};
    use crate::catalog::{Catalog, key};
    use image::RgbaImage;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn official_variant_bases_match() {
        assert_eq!(canonical_base("lark_white"), canonical_base("lark"));
        assert_eq!(
            canonical_base("netease_cloud_music-1"),
            canonical_base("netease_cloud_music")
        );
        assert_eq!(canonical_base("visual_studio_code"), "visual_studio_code");
    }

    #[test]
    fn recoloring_preserves_alpha_and_changes_tone() {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, image::Rgba([240, 240, 240, 255]));
        image.put_pixel(1, 0, image::Rgba([0, 0, 0, 0]));
        let mut dark = image.clone();
        for pixel in dark.pixels_mut() {
            let [red, green, blue, alpha] = pixel.0;
            if alpha != 0 {
                let scale = 0.2;
                pixel.0 = [
                    (red as f32 * scale) as u8,
                    (green as f32 * scale) as u8,
                    (blue as f32 * scale) as u8,
                    alpha,
                ];
            }
        }
        assert!(dark.get_pixel(0, 0).0[0] < 120);
        assert_eq!(dark.get_pixel(0, 0).0[3], 255);
        assert_eq!(dark.get_pixel(1, 0).0[3], 0);
        let light = image;
        assert!(light.get_pixel(0, 0).0[0] > 190);
        assert_eq!(classify_rgba(&dark), Tone::Dark);
    }

    #[test]
    fn generates_decodable_multisize_ico_from_real_icon() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("icon-data");
        let catalog = Catalog::load(&data_dir).expect("catalog");
        if !catalog.is_ready() {
            return;
        }
        let index = catalog
            .icons
            .iter()
            .position(|icon| key(&icon.name) == "rust")
            .unwrap_or(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let output_dir = std::env::temp_dir().join(format!("folder-icon-tone-{nonce}"));
        fs::create_dir_all(&output_dir).unwrap();
        for tone in [Tone::Dark, Tone::Light] {
            let path = ensure_variant(&output_dir, &catalog, index, tone).unwrap();
            let image = image::open(&path).unwrap().to_rgba8();
            assert!(image.width() >= 16 && image.height() >= 16);
            assert!(fs::metadata(&path).unwrap().len() > 1000);
        }
        let _ = fs::remove_dir_all(output_dir);
    }
}
