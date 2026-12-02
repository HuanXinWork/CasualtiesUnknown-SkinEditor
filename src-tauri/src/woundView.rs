// 医疗面板配置（`WoundView/woundview.json`，兼容回退根目录 `woundview.json`）与原版 T-Pose 布局常量。
#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use crate::apiLayer::ApiError;
use crate::dataPaths;
use crate::skinLoader::{canonicalSpeciesName, isSpeciesSubdir};

pub const WOUND_VIEW_DIR: &str = "WoundView";
pub const WOUND_VIEW_CONFIG_FILE: &str = "woundview.json";

/// 原版医疗终端配色默认值，对齐 SkinSync `SkinSyncSettings.DefaultWoundPanel*Hex`。
pub const DEFAULT_PANEL_COLOR: &str = "#2D4230";
pub const DEFAULT_PANEL_ACCENT_COLOR: &str = "#2FE081";
pub const DEFAULT_PANEL_TEXT_COLOR: &str = "#18B93B";
pub const DEFAULT_PANEL_CRIT_TEXT_COLOR: &str = "#FF0008";

/// 原版医疗面板 T-Pose 肢体布局项（坐标源自 `SampleScene.unity` `anchoredPosition / 3`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WoundPartLayout {
    pub id: &'static str,
    pub midName: &'static str,
    pub outName: &'static str,
    pub baseW: u32,
    pub baseH: u32,
    pub expandW: Option<u32>,
    pub expandH: Option<u32>,
    pub cx: f32,
    pub cy: f32,
    pub paired: bool,
    pub zOrder: i32,
}

pub const WOUND_LAYOUT: &[WoundPartLayout] = &[
    WoundPartLayout {
        id: "head",
        midName: "headMiddle",
        outName: "headoutline",
        baseW: 46,
        baseH: 45,
        expandW: Some(66),
        expandH: Some(69),
        cx: 0.0,
        cy: -79.5,
        paired: false,
        zOrder: 30,
    },
    WoundPartLayout {
        id: "thorax",
        midName: "thoraxMiddle",
        outName: "thoraxOutline",
        baseW: 38,
        baseH: 33,
        expandW: Some(134),
        expandH: Some(101),
        cx: 0.0,
        cy: -41.5,
        paired: false,
        zOrder: 10,
    },
    WoundPartLayout {
        id: "abdomen",
        midName: "abdomenMiddle",
        outName: "abdomenOutline",
        baseW: 40,
        baseH: 30,
        expandW: Some(56),
        expandH: Some(46),
        cx: 0.0,
        cy: -10.0,
        paired: false,
        zOrder: 15,
    },
    WoundPartLayout {
        id: "arm",
        midName: "armMiddle",
        outName: "armOutline",
        baseW: 36,
        baseH: 21,
        expandW: None,
        expandH: None,
        cx: -32.0,
        cy: -46.5,
        paired: true,
        zOrder: 20,
    },
    WoundPartLayout {
        id: "forearm",
        midName: "forearmMiddle",
        outName: "forearmOutline",
        baseW: 34,
        baseH: 17,
        expandW: None,
        expandH: None,
        cx: -67.0,
        cy: -43.5,
        paired: true,
        zOrder: 21,
    },
    WoundPartLayout {
        id: "hand",
        midName: "handMiddle",
        outName: "handOutline",
        baseW: 29,
        baseH: 27,
        expandW: None,
        expandH: None,
        cx: -97.5,
        cy: -43.5,
        paired: true,
        zOrder: 22,
    },
    WoundPartLayout {
        id: "thigh",
        midName: "thighMiddle",
        outName: "thighOutline",
        baseW: 31,
        baseH: 44,
        expandW: None,
        expandH: None,
        cx: -15.5,
        cy: 22.0,
        paired: true,
        zOrder: 18,
    },
    WoundPartLayout {
        id: "crus",
        midName: "crusMiddle",
        outName: "crusOutline",
        baseW: 24,
        baseH: 25,
        expandW: None,
        expandH: None,
        cx: -16.0,
        cy: 53.5,
        paired: true,
        zOrder: 19,
    },
    WoundPartLayout {
        id: "foot",
        midName: "footMiddle",
        outName: "footOutline",
        baseW: 24,
        baseH: 32,
        expandW: None,
        expandH: None,
        cx: -16.0,
        cy: 78.0,
        paired: true,
        zOrder: 20,
    },
];

fn defaultVersion() -> u32 {
    1
}

fn defaultTrue() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct WoundLocaleEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speciesLabel: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct WoundViewSection {
    #[serde(default, alias = "panelBgColor", skip_serializing_if = "Option::is_none")]
    pub panelColor: Option<String>,
    #[serde(default, alias = "accentColor", skip_serializing_if = "Option::is_none")]
    pub panelAccentColor: Option<String>,
    #[serde(default, alias = "normalTextColor", skip_serializing_if = "Option::is_none")]
    pub panelTextColor: Option<String>,
    #[serde(default, alias = "critTextColor", skip_serializing_if = "Option::is_none")]
    pub panelCritTextColor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coloredMuscleDamageTint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speciesLabel: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserializeWoundLocales",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub locales: BTreeMap<String, WoundLocaleEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WoundViewConfig {
    #[serde(default = "defaultVersion")]
    pub version: u32,
    #[serde(default, alias = "panelBgColor", skip_serializing_if = "Option::is_none")]
    pub panelColor: Option<String>,
    #[serde(default, alias = "accentColor", skip_serializing_if = "Option::is_none")]
    pub panelAccentColor: Option<String>,
    #[serde(default, alias = "normalTextColor", skip_serializing_if = "Option::is_none")]
    pub panelTextColor: Option<String>,
    #[serde(default, alias = "critTextColor", skip_serializing_if = "Option::is_none")]
    pub panelCritTextColor: Option<String>,
    #[serde(default = "defaultTrue")]
    pub coloredMuscleDamageTint: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speciesLabel: Option<String>,
    #[serde(
        default,
        deserialize_with = "deserializeWoundLocales",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub locales: BTreeMap<String, WoundLocaleEntry>,
    #[serde(
        default,
        deserialize_with = "deserializeWoundByCharacter",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub byCharacter: BTreeMap<String, WoundViewSection>,
}

impl Default for WoundViewConfig {
    fn default() -> Self {
        Self {
            version: 1,
            panelColor: None,
            panelAccentColor: None,
            panelTextColor: None,
            panelCritTextColor: None,
            coloredMuscleDamageTint: true,
            speciesLabel: None,
            locales: BTreeMap::new(),
            byCharacter: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedWoundViewTheme {
    pub panelColor: String,
    pub panelAccentColor: String,
    pub panelTextColor: String,
    pub panelCritTextColor: String,
    pub coloredMuscleDamageTint: bool,
    pub speciesLabel: Option<String>,
}

pub fn woundViewConfigPath(skinDir: &Path) -> PathBuf {
    skinDir.join(WOUND_VIEW_DIR).join(WOUND_VIEW_CONFIG_FILE)
}

pub fn legacyWoundViewConfigPath(skinDir: &Path) -> PathBuf {
    skinDir.join(WOUND_VIEW_CONFIG_FILE)
}

/// 严格校验 `#RRGGBB` 或 `#RRGGBBAA` 十六进制颜色串；空串视为清空/沿用默认并放行。
pub fn isValidHexColor(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    let Some(hex) = trimmed.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 6 || hex.len() == 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parseHexColorRgba(raw: &str) -> Option<[u8; 4]> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#')?;
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    let a = if hex.len() == 8 {
        u8::from_str_radix(&hex[6..8], 16).ok()?
    } else {
        255
    };
    Some([r, g, b, a])
}

/// 按语言码回退匹配本地化表（对齐 SkinSync `MenuPortraitConfigLoader.TryMatchLocale`，兼容社区中文包名称）。
pub fn matchLocale<'a, T>(map: &'a BTreeMap<String, T>, langName: &str) -> Option<&'a T> {
    let norm = langName.trim();
    if map.is_empty() || norm.is_empty() {
        return None;
    }
    if let Some(v) = map.get(norm) {
        return Some(v);
    }
    if let Some((_, v)) = map.iter().find(|(k, _)| k.eq_ignore_ascii_case(norm)) {
        return Some(v);
    }
    let lower = norm.to_ascii_lowercase();
    let prefix = if lower.starts_with("zh")
        || lower.contains("chinese")
        || lower.contains("wiki-translations")
    {
        Some("zh")
    } else if lower.starts_with("en") {
        Some("en")
    } else {
        None
    }?;
    map.iter()
        .find(|(k, _)| {
            let kl = k.to_ascii_lowercase();
            kl == prefix
                || kl.starts_with(&format!("{}-", prefix))
                || kl.starts_with(&format!("{}_", prefix))
        })
        .map(|(_, v)| v)
}

/// 解析 `woundview.json` 原文，兼容字段别名并发出现、字符串/对象双形态 `locales` 及数字/缩写 `byCharacter` 键。
pub fn parseWoundViewConfig(raw: &str) -> Result<WoundViewConfig, ApiError> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let val: serde_json::Value = serde_json::from_str(text).map_err(|e| ApiError {
        code: "parse_failed".into(),
        message: format!("parse woundview.json failed: {}", e),
    })?;
    let obj = val.as_object().ok_or_else(|| ApiError {
        code: "parse_failed".into(),
        message: "woundview.json root must be a JSON object".into(),
    })?;
    let rootSec = parseSectionValue(obj);
    let version = obj
        .get("version")
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)
        .unwrap_or(1);

    let mut byCharacter = BTreeMap::new();
    if let Some(byCharObj) = obj.get("byCharacter").and_then(|v| v.as_object()) {
        for (k, v) in byCharObj {
            if let (Some(species), Some(secObj)) = (canonicalSpeciesName(k), v.as_object()) {
                byCharacter.insert(species.to_string(), parseSectionValue(secObj));
            }
        }
    }

    Ok(WoundViewConfig {
        version,
        panelColor: rootSec.panelColor,
        panelAccentColor: rootSec.panelAccentColor,
        panelTextColor: rootSec.panelTextColor,
        panelCritTextColor: rootSec.panelCritTextColor,
        coloredMuscleDamageTint: rootSec.coloredMuscleDamageTint.unwrap_or(true),
        speciesLabel: rootSec.speciesLabel,
        locales: rootSec.locales,
        byCharacter,
    })
}

/// 优先读取 `WoundView/woundview.json`，缺失时兼容回退皮肤根目录 `woundview.json`。
pub fn loadWoundViewConfig(skinDir: &Path) -> WoundViewConfig {
    let primary = woundViewConfigPath(skinDir);
    let fallback = legacyWoundViewConfigPath(skinDir);
    let path = if primary.is_file() {
        primary
    } else if fallback.is_file() {
        fallback
    } else {
        return WoundViewConfig::default();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return WoundViewConfig::default();
    };
    parseWoundViewConfig(&raw).unwrap_or_default()
}

pub fn validateWoundViewConfig(cfg: &WoundViewConfig) -> Result<(), ApiError> {
    validateOptionalColor("panelColor", cfg.panelColor.as_deref())?;
    validateOptionalColor("panelAccentColor", cfg.panelAccentColor.as_deref())?;
    validateOptionalColor("panelTextColor", cfg.panelTextColor.as_deref())?;
    validateOptionalColor("panelCritTextColor", cfg.panelCritTextColor.as_deref())?;
    for (species, sec) in &cfg.byCharacter {
        if !isSpeciesSubdir(species) {
            return Err(ApiError {
                code: "invalid_config".into(),
                message: format!("unsupported byCharacter species: {}", species),
            });
        }
        validateOptionalColor(
            &format!("byCharacter.{}.panelColor", species),
            sec.panelColor.as_deref(),
        )?;
        validateOptionalColor(
            &format!("byCharacter.{}.panelAccentColor", species),
            sec.panelAccentColor.as_deref(),
        )?;
        validateOptionalColor(
            &format!("byCharacter.{}.panelTextColor", species),
            sec.panelTextColor.as_deref(),
        )?;
        validateOptionalColor(
            &format!("byCharacter.{}.panelCritTextColor", species),
            sec.panelCritTextColor.as_deref(),
        )?;
    }
    Ok(())
}

/// 校验并规范写入 `<skinDir>/WoundView/woundview.json`（始终走 `atomicWrite`）。
pub fn saveWoundViewConfig(skinDir: &Path, cfg: &WoundViewConfig) -> Result<(), ApiError> {
    validateWoundViewConfig(cfg)?;
    let mut normalized = cfg.clone();
    if normalized.version == 0 {
        normalized.version = 1;
    }
    let path = woundViewConfigPath(skinDir);
    let bytes = serde_json::to_vec_pretty(&normalized).map_err(|e| ApiError {
        code: "encode_failed".into(),
        message: format!("serialize woundview.json failed: {}", e),
    })?;
    dataPaths::atomicWrite(&path, &bytes).map_err(|e| ApiError {
        code: "io_failed".into(),
        message: format!("write {} failed: {}", path.display(), e),
    })
}

pub fn resolveWoundViewTheme(
    cfg: &WoundViewConfig,
    species: Option<&str>,
    locale: Option<&str>,
) -> ResolvedWoundViewTheme {
    let mut out = ResolvedWoundViewTheme {
        panelColor: pickColor(cfg.panelColor.as_deref()).unwrap_or(DEFAULT_PANEL_COLOR).into(),
        panelAccentColor: pickColor(cfg.panelAccentColor.as_deref())
            .unwrap_or(DEFAULT_PANEL_ACCENT_COLOR)
            .into(),
        panelTextColor: pickColor(cfg.panelTextColor.as_deref())
            .unwrap_or(DEFAULT_PANEL_TEXT_COLOR)
            .into(),
        panelCritTextColor: pickColor(cfg.panelCritTextColor.as_deref())
            .unwrap_or(DEFAULT_PANEL_CRIT_TEXT_COLOR)
            .into(),
        coloredMuscleDamageTint: cfg.coloredMuscleDamageTint,
        speciesLabel: pickNonEmpty(cfg.speciesLabel.as_deref()).map(str::to_string),
    };
    if let Some(lang) = locale {
        if let Some(lbl) = matchLocale(&cfg.locales, lang)
            .and_then(|e| pickNonEmpty(e.speciesLabel.as_deref()))
        {
            out.speciesLabel = Some(lbl.to_string());
        }
    }
    if let Some(sec) = species
        .and_then(canonicalSpeciesName)
        .and_then(|sp| cfg.byCharacter.get(sp))
    {
        if let Some(c) = pickColor(sec.panelColor.as_deref()) {
            out.panelColor = c.to_string();
        }
        if let Some(c) = pickColor(sec.panelAccentColor.as_deref()) {
            out.panelAccentColor = c.to_string();
        }
        if let Some(c) = pickColor(sec.panelTextColor.as_deref()) {
            out.panelTextColor = c.to_string();
        }
        if let Some(c) = pickColor(sec.panelCritTextColor.as_deref()) {
            out.panelCritTextColor = c.to_string();
        }
        if let Some(tint) = sec.coloredMuscleDamageTint {
            out.coloredMuscleDamageTint = tint;
        }
        if let Some(lbl) = pickNonEmpty(sec.speciesLabel.as_deref()) {
            out.speciesLabel = Some(lbl.to_string());
        }
        if let Some(lang) = locale {
            if let Some(lbl) = matchLocale(&sec.locales, lang)
                .and_then(|e| pickNonEmpty(e.speciesLabel.as_deref()))
            {
                out.speciesLabel = Some(lbl.to_string());
            }
        }
    }
    out
}

fn pickColor(opt: Option<&str>) -> Option<&str> {
    let s = opt?.trim();
    if !s.is_empty() && isValidHexColor(s) {
        Some(s)
    } else {
        None
    }
}

fn pickNonEmpty(opt: Option<&str>) -> Option<&str> {
    let s = opt?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn validateOptionalColor(field: &str, value: Option<&str>) -> Result<(), ApiError> {
    if let Some(raw) = value {
        if !isValidHexColor(raw) {
            return Err(ApiError {
                code: "invalid_color".into(),
                message: format!("invalid hex color for {}: '{}'", field, raw),
            });
        }
    }
    Ok(())
}

fn readStrOpt(obj: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parseSectionValue(obj: &serde_json::Map<String, serde_json::Value>) -> WoundViewSection {
    let mut locales = BTreeMap::new();
    if let Some(locObj) = obj.get("locales").and_then(|v| v.as_object()) {
        for (lang, entryVal) in locObj {
            let lbl = if let Some(s) = entryVal.as_str() {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_string())
            } else if let Some(eo) = entryVal.as_object() {
                readStrOpt(eo, "speciesLabel")
            } else {
                None
            };
            if let Some(label) = lbl {
                locales.insert(
                    lang.clone(),
                    WoundLocaleEntry {
                        speciesLabel: Some(label),
                    },
                );
            }
        }
    }
    WoundViewSection {
        panelColor: readStrOpt(obj, "panelColor").or_else(|| readStrOpt(obj, "panelBgColor")),
        panelAccentColor: readStrOpt(obj, "panelAccentColor")
            .or_else(|| readStrOpt(obj, "accentColor")),
        panelTextColor: readStrOpt(obj, "panelTextColor")
            .or_else(|| readStrOpt(obj, "normalTextColor")),
        panelCritTextColor: readStrOpt(obj, "panelCritTextColor")
            .or_else(|| readStrOpt(obj, "critTextColor")),
        coloredMuscleDamageTint: obj.get("coloredMuscleDamageTint").and_then(|v| v.as_bool()),
        speciesLabel: readStrOpt(obj, "speciesLabel"),
        locales,
    }
}

fn deserializeWoundLocales<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, WoundLocaleEntry>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawLocale {
        Plain(String),
        Object(WoundLocaleEntry),
    }
    let raw = Option::<BTreeMap<String, RawLocale>>::deserialize(deserializer)?.unwrap_or_default();
    let mut out = BTreeMap::new();
    for (lang, val) in raw {
        let entry = match val {
            RawLocale::Plain(s) => WoundLocaleEntry {
                speciesLabel: (!s.trim().is_empty()).then(|| s.trim().to_string()),
            },
            RawLocale::Object(e) => e,
        };
        if entry.speciesLabel.is_some() {
            out.insert(lang, entry);
        }
    }
    Ok(out)
}

fn deserializeWoundByCharacter<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, WoundViewSection>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw =
        Option::<BTreeMap<String, WoundViewSection>>::deserialize(deserializer)?.unwrap_or_default();
    let mut out = BTreeMap::new();
    for (k, sec) in raw {
        let key = canonicalSpeciesName(&k)
            .map(str::to_string)
            .unwrap_or(k);
        out.insert(key, sec);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn tmpDir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "spe_woundView_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn hexColorValidationAndParsing() {
        assert!(isValidHexColor(""));
        assert!(isValidHexColor("   "));
        assert!(isValidHexColor("#2D4230"));
        assert!(isValidHexColor("#2fe081ff"));
        assert!(!isValidHexColor("2D4230"));
        assert!(!isValidHexColor("#FFF"));
        assert!(!isValidHexColor("#12345"));
        assert!(!isValidHexColor("#1234567"));
        assert!(!isValidHexColor("#GGGGGG"));
        assert_eq!(parseHexColorRgba("#2D4230"), Some([0x2D, 0x42, 0x30, 0xFF]));
        assert_eq!(parseHexColorRgba("#FF000880"), Some([0xFF, 0x00, 0x08, 0x80]));
    }

    #[test]
    fn parsesEmbeddedDefaultAndAliasesAndLocales() {
        let raw = String::from_utf8(
            crate::embeddedTemplateBytes("WoundView/woundview.json").expect("embedded woundview"),
        )
        .unwrap();
        let cfg = parseWoundViewConfig(&raw).expect("parse embedded");
        assert_eq!(cfg.version, 1);
        assert_eq!(cfg.panelColor.as_deref(), Some(DEFAULT_PANEL_COLOR));
        assert_eq!(cfg.panelAccentColor.as_deref(), Some(DEFAULT_PANEL_ACCENT_COLOR));
        assert_eq!(cfg.panelTextColor.as_deref(), Some(DEFAULT_PANEL_TEXT_COLOR));
        assert_eq!(cfg.panelCritTextColor.as_deref(), Some(DEFAULT_PANEL_CRIT_TEXT_COLOR));
        assert!(cfg.coloredMuscleDamageTint);

        let aliasJson = r##"{
            "panelBgColor": "#112233",
            "accentColor": "#44556677",
            "normalTextColor": "#AABBCC",
            "critTextColor": "#DDEEFF",
            "coloredMuscleDamageTint": false,
            "locales": { "zh-CN": "实验体", "en": { "speciesLabel": "Exp" } },
            "byCharacter": {
                "1": { "panelColor": "#010203", "speciesLabel": "MilkyCustom" }
            }
        }"##;
        let parsed = parseWoundViewConfig(aliasJson).expect("parse aliases");
        assert_eq!(parsed.panelColor.as_deref(), Some("#112233"));
        assert_eq!(parsed.panelAccentColor.as_deref(), Some("#44556677"));
        assert_eq!(parsed.panelTextColor.as_deref(), Some("#AABBCC"));
        assert_eq!(parsed.panelCritTextColor.as_deref(), Some("#DDEEFF"));
        assert!(!parsed.coloredMuscleDamageTint);
        assert_eq!(
            parsed.locales.get("zh-CN").and_then(|e| e.speciesLabel.as_deref()),
            Some("实验体")
        );
        let theme = resolveWoundViewTheme(&parsed, Some("Milky"), Some("zh-CN"));
        assert_eq!(theme.panelColor, "#010203");
        assert_eq!(theme.speciesLabel.as_deref(), Some("MilkyCustom"));
    }

    #[test]
    fn fallbackRootReadAndCanonicalSaveValidation() {
        let dir = tmpDir("io");
        fs::write(dir.join("woundview.json"), r##"{"panelBgColor":"#102030"}"##).unwrap();
        let loaded = loadWoundViewConfig(&dir);
        assert_eq!(loaded.panelColor.as_deref(), Some("#102030"));

        let mut bad = WoundViewConfig::default();
        bad.panelColor = Some("not-a-color".into());
        assert_eq!(saveWoundViewConfig(&dir, &bad).unwrap_err().code, "invalid_color");

        let mut badSpecies = WoundViewConfig::default();
        badSpecies.byCharacter.insert("Alien".into(), WoundViewSection::default());
        assert_eq!(
            saveWoundViewConfig(&dir, &badSpecies).unwrap_err().code,
            "invalid_config"
        );

        let mut valid = WoundViewConfig::default();
        valid.panelColor = Some("#2D4230".into());
        valid.speciesLabel = Some("CustomExp".into());
        saveWoundViewConfig(&dir, &valid).expect("save");
        assert!(dir.join("WoundView/woundview.json").is_file());
        let reloaded = loadWoundViewConfig(&dir);
        assert_eq!(reloaded.panelColor.as_deref(), Some("#2D4230"));
        assert_eq!(reloaded.speciesLabel.as_deref(), Some("CustomExp"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn layoutTableMatchesUnitySpec() {
        assert_eq!(WOUND_LAYOUT.len(), 9);
        let head = WOUND_LAYOUT.iter().find(|p| p.id == "head").unwrap();
        assert_eq!((head.midName, head.outName), ("headMiddle", "headoutline"));
        assert_eq!((head.baseW, head.baseH, head.expandW, head.expandH), (46, 45, Some(66), Some(69)));
        assert_eq!((head.cx, head.cy, head.paired, head.zOrder), (0.0, -79.5, false, 30));
        let thorax = WOUND_LAYOUT.iter().find(|p| p.id == "thorax").unwrap();
        assert_eq!((thorax.expandW, thorax.expandH), (Some(134), Some(101)));
        let pairedCount = WOUND_LAYOUT.iter().filter(|p| p.paired).count();
        assert_eq!(pairedCount, 6);
    }
}
