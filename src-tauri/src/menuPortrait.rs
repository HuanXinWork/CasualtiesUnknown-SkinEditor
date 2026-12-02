// 主界面立绘与选角档案配置（`Menu/menu.json`）读写校验与贴图槽位探测，对齐 SkinSync `MenuPortraitConfigLoader`。
#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::apiLayer::ApiError;
use crate::dataPaths;
use crate::skinLoader::{canonicalSpeciesName, isSpeciesSubdir};
use crate::woundView::matchLocale;

pub const MENU_DIR: &str = "Menu";
pub const MENU_CONFIG_FILE: &str = "menu.json";

pub const OFFSET_MIN: f32 = -4000.0;
pub const OFFSET_MAX: f32 = 4000.0;
pub const SCALE_MIN: f32 = 0.1;
pub const SCALE_MAX: f32 = 5.0;

fn defaultVersion() -> u32 {
    1
}

fn defaultTrue() -> bool {
    true
}

fn defaultScale() -> f32 {
    1.0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MenuLocaleText {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectName: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectDesc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectQuirks: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MenuPortraitSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserveAspect: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectPreserveAspect: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointFilter: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hideOriginalOutline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hideOriginalShine: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hideOriginalSelectFrame: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portraitOffsetX: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portraitOffsetY: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portraitScale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectOffsetX: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectOffsetY: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectScale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titleOffsetX: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub titleOffsetY: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectName: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectDesc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectQuirks: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locales: BTreeMap<String, MenuLocaleText>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MenuPortraitConfig {
    #[serde(default = "defaultVersion")]
    pub version: u32,
    #[serde(default = "defaultTrue")]
    pub preserveAspect: bool,
    #[serde(default = "defaultTrue")]
    pub selectPreserveAspect: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointFilter: Option<bool>,
    #[serde(default = "defaultTrue")]
    pub hideOriginalOutline: bool,
    #[serde(default = "defaultTrue")]
    pub hideOriginalShine: bool,
    #[serde(default = "defaultTrue")]
    pub hideOriginalSelectFrame: bool,
    #[serde(default)]
    pub portraitOffsetX: f32,
    #[serde(default)]
    pub portraitOffsetY: f32,
    #[serde(default = "defaultScale")]
    pub portraitScale: f32,
    #[serde(default)]
    pub selectOffsetX: f32,
    #[serde(default)]
    pub selectOffsetY: f32,
    #[serde(default = "defaultScale")]
    pub selectScale: f32,
    #[serde(default)]
    pub titleOffsetX: f32,
    #[serde(default)]
    pub titleOffsetY: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectName: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectDesc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectQuirks: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locales: BTreeMap<String, MenuLocaleText>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub byCharacter: BTreeMap<String, MenuPortraitSection>,
}

impl Default for MenuPortraitConfig {
    fn default() -> Self {
        Self {
            version: 1,
            preserveAspect: true,
            selectPreserveAspect: true,
            pointFilter: None,
            hideOriginalOutline: true,
            hideOriginalShine: true,
            hideOriginalSelectFrame: true,
            portraitOffsetX: 0.0,
            portraitOffsetY: 0.0,
            portraitScale: 1.0,
            selectOffsetX: 0.0,
            selectOffsetY: 0.0,
            selectScale: 1.0,
            titleOffsetX: 0.0,
            titleOffsetY: 0.0,
            selectName: None,
            selectDesc: None,
            selectQuirks: None,
            locales: BTreeMap::new(),
            byCharacter: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedMenuSettings {
    pub preserveAspect: bool,
    pub selectPreserveAspect: bool,
    pub pointFilter: Option<bool>,
    pub hideOriginalOutline: bool,
    pub hideOriginalShine: bool,
    pub hideOriginalSelectFrame: bool,
    pub portraitOffsetX: f32,
    pub portraitOffsetY: f32,
    pub portraitScale: f32,
    pub selectOffsetX: f32,
    pub selectOffsetY: f32,
    pub selectScale: f32,
    pub titleOffsetX: f32,
    pub titleOffsetY: f32,
    pub selectName: Option<String>,
    pub selectDesc: Option<String>,
    pub selectQuirks: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuTextureSlot {
    Portrait,
    Blink1,
    Blink2,
    Outline,
    Shine,
    SelectInner,
    SelectFrame,
}

impl MenuTextureSlot {
    pub const ALL: &'static [MenuTextureSlot] = &[
        MenuTextureSlot::Portrait,
        MenuTextureSlot::Blink1,
        MenuTextureSlot::Blink2,
        MenuTextureSlot::Outline,
        MenuTextureSlot::Shine,
        MenuTextureSlot::SelectInner,
        MenuTextureSlot::SelectFrame,
    ];

    /// 按 SkinSync `MenuPortraitAttacher` 优先级返回各槽位兼容的贴图文件主名列表。
    pub fn candidates(self) -> &'static [&'static str] {
        match self {
            MenuTextureSlot::Portrait => &["portrait", "idle", "menu"],
            MenuTextureSlot::Blink1 => &["portrait_blink1", "blink1"],
            MenuTextureSlot::Blink2 => &["portrait_blink2", "blink2"],
            MenuTextureSlot::Outline => &["outline", "portrait_outline"],
            MenuTextureSlot::Shine => &["shine", "portrait_shine"],
            MenuTextureSlot::SelectInner => &["select", "select_inner", "card"],
            MenuTextureSlot::SelectFrame => &["select_frame", "selectFrame", "card_frame"],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MenuSlotProbe {
    pub slot: MenuTextureSlot,
    pub partName: Option<String>,
    pub relPath: Option<String>,
    pub fromSpeciesDir: bool,
    pub width: u32,
    pub height: u32,
}

pub fn menuConfigPath(skinDir: &Path) -> PathBuf {
    skinDir.join(MENU_DIR).join(MENU_CONFIG_FILE)
}

pub fn parseMenuPortraitConfig(raw: &str) -> Result<MenuPortraitConfig, ApiError> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut cfg: MenuPortraitConfig = serde_json::from_str(text).map_err(|e| ApiError {
        code: "parse_failed".into(),
        message: format!("parse Menu/menu.json failed: {}", e),
    })?;
    if cfg.version == 0 {
        cfg.version = 1;
    }
    clampConfigOnRead(&mut cfg);
    let mut normalizedByChar = BTreeMap::new();
    for (k, mut sec) in std::mem::take(&mut cfg.byCharacter) {
        if let Some(species) = canonicalSpeciesName(&k) {
            clampSectionOnRead(&mut sec);
            normalizedByChar.insert(species.to_string(), sec);
        }
    }
    cfg.byCharacter = normalizedByChar;
    Ok(cfg)
}

pub fn loadMenuPortraitConfig(skinDir: &Path) -> MenuPortraitConfig {
    let path = menuConfigPath(skinDir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return MenuPortraitConfig::default();
    };
    parseMenuPortraitConfig(&raw).unwrap_or_default()
}

pub fn validateMenuPortraitConfig(cfg: &MenuPortraitConfig) -> Result<(), ApiError> {
    checkRange("portraitOffsetX", cfg.portraitOffsetX, OFFSET_MIN, OFFSET_MAX)?;
    checkRange("portraitOffsetY", cfg.portraitOffsetY, OFFSET_MIN, OFFSET_MAX)?;
    checkRange("portraitScale", cfg.portraitScale, SCALE_MIN, SCALE_MAX)?;
    checkRange("selectOffsetX", cfg.selectOffsetX, OFFSET_MIN, OFFSET_MAX)?;
    checkRange("selectOffsetY", cfg.selectOffsetY, OFFSET_MIN, OFFSET_MAX)?;
    checkRange("selectScale", cfg.selectScale, SCALE_MIN, SCALE_MAX)?;
    checkRange("titleOffsetX", cfg.titleOffsetX, OFFSET_MIN, OFFSET_MAX)?;
    checkRange("titleOffsetY", cfg.titleOffsetY, OFFSET_MIN, OFFSET_MAX)?;
    for (species, sec) in &cfg.byCharacter {
        if !isSpeciesSubdir(species) {
            return Err(ApiError {
                code: "invalid_config".into(),
                message: format!("unsupported byCharacter species: {}", species),
            });
        }
        validateSectionRanges(species, sec)?;
    }
    Ok(())
}

pub fn saveMenuPortraitConfig(skinDir: &Path, cfg: &MenuPortraitConfig) -> Result<(), ApiError> {
    validateMenuPortraitConfig(cfg)?;
    let mut normalized = cfg.clone();
    if normalized.version == 0 {
        normalized.version = 1;
    }
    let path = menuConfigPath(skinDir);
    let bytes = serde_json::to_vec_pretty(&normalized).map_err(|e| ApiError {
        code: "encode_failed".into(),
        message: format!("serialize Menu/menu.json failed: {}", e),
    })?;
    dataPaths::atomicWrite(&path, &bytes).map_err(|e| ApiError {
        code: "io_failed".into(),
        message: format!("write {} failed: {}", path.display(), e),
    })
}

pub fn resolveMenuSettings(
    cfg: &MenuPortraitConfig,
    species: Option<&str>,
    locale: Option<&str>,
) -> ResolvedMenuSettings {
    let mut out = ResolvedMenuSettings {
        preserveAspect: cfg.preserveAspect,
        selectPreserveAspect: cfg.selectPreserveAspect,
        pointFilter: cfg.pointFilter,
        hideOriginalOutline: cfg.hideOriginalOutline,
        hideOriginalShine: cfg.hideOriginalShine,
        hideOriginalSelectFrame: cfg.hideOriginalSelectFrame,
        portraitOffsetX: cfg.portraitOffsetX,
        portraitOffsetY: cfg.portraitOffsetY,
        portraitScale: cfg.portraitScale,
        selectOffsetX: cfg.selectOffsetX,
        selectOffsetY: cfg.selectOffsetY,
        selectScale: cfg.selectScale,
        titleOffsetX: cfg.titleOffsetX,
        titleOffsetY: cfg.titleOffsetY,
        selectName: cfg.selectName.clone(),
        selectDesc: cfg.selectDesc.clone(),
        selectQuirks: cfg.selectQuirks.clone(),
    };
    if let Some(lang) = locale {
        applyLocaleText(&mut out, matchLocale(&cfg.locales, lang));
    }
    if let Some(sec) = species
        .and_then(canonicalSpeciesName)
        .and_then(|sp| cfg.byCharacter.get(sp))
    {
        if let Some(v) = sec.preserveAspect {
            out.preserveAspect = v;
        }
        if let Some(v) = sec.selectPreserveAspect {
            out.selectPreserveAspect = v;
        }
        if let Some(v) = sec.pointFilter {
            out.pointFilter = Some(v);
        }
        if let Some(v) = sec.hideOriginalOutline {
            out.hideOriginalOutline = v;
        }
        if let Some(v) = sec.hideOriginalShine {
            out.hideOriginalShine = v;
        }
        if let Some(v) = sec.hideOriginalSelectFrame {
            out.hideOriginalSelectFrame = v;
        }
        if let Some(v) = sec.portraitOffsetX {
            out.portraitOffsetX = v;
        }
        if let Some(v) = sec.portraitOffsetY {
            out.portraitOffsetY = v;
        }
        if let Some(v) = sec.portraitScale {
            out.portraitScale = v;
        }
        if let Some(v) = sec.selectOffsetX {
            out.selectOffsetX = v;
        }
        if let Some(v) = sec.selectOffsetY {
            out.selectOffsetY = v;
        }
        if let Some(v) = sec.selectScale {
            out.selectScale = v;
        }
        if let Some(v) = sec.titleOffsetX {
            out.titleOffsetX = v;
        }
        if let Some(v) = sec.titleOffsetY {
            out.titleOffsetY = v;
        }
        if sec.selectName.as_deref().is_some_and(|s| !s.is_empty()) {
            out.selectName = sec.selectName.clone();
        }
        if sec.selectDesc.as_deref().is_some_and(|s| !s.is_empty()) {
            out.selectDesc = sec.selectDesc.clone();
        }
        if sec.selectQuirks.as_deref().is_some_and(|s| !s.is_empty()) {
            out.selectQuirks = sec.selectQuirks.clone();
        }
        if let Some(lang) = locale {
            applyLocaleText(&mut out, matchLocale(&sec.locales, lang));
        }
    }
    out
}

/// 按「物种目录优先、Menu 根目录兜底」探测指定槽位贴图，兼容所有别名与大小写。
pub fn probeMenuSlot(
    skinDir: &Path,
    species: Option<&str>,
    slot: MenuTextureSlot,
) -> MenuSlotProbe {
    let menuDir = skinDir.join(MENU_DIR);
    let candidates = slot.candidates();
    if let Some(canonicalSp) = species.and_then(canonicalSpeciesName) {
        let spDir = menuDir.join(canonicalSp);
        if let Some((stem, hitPath)) = findPngCandidate(&spDir, candidates) {
            let (width, height) = readDims(&hitPath);
            return MenuSlotProbe {
                slot,
                partName: Some(format!("{}/{}", canonicalSp, stem)),
                relPath: Some(format!("{}/{}/{}.png", MENU_DIR, canonicalSp, stem)),
                fromSpeciesDir: true,
                width,
                height,
            };
        }
    }
    if let Some((stem, hitPath)) = findPngCandidate(&menuDir, candidates) {
        let (width, height) = readDims(&hitPath);
        return MenuSlotProbe {
            slot,
            partName: Some(stem.clone()),
            relPath: Some(format!("{}/{}.png", MENU_DIR, stem)),
            fromSpeciesDir: false,
            width,
            height,
        };
    }
    MenuSlotProbe {
        slot,
        partName: None,
        relPath: None,
        fromSpeciesDir: false,
        width: 0,
        height: 0,
    }
}

pub fn probeAllMenuSlots(skinDir: &Path, species: Option<&str>) -> Vec<MenuSlotProbe> {
    MenuTextureSlot::ALL
        .iter()
        .map(|&slot| probeMenuSlot(skinDir, species, slot))
        .collect()
}

fn findPngCandidate(dir: &Path, candidates: &[&str]) -> Option<(String, PathBuf)> {
    if !dir.is_dir() {
        return None;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    let pngFiles: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_file() {
                return None;
            }
            let ext = p.extension().and_then(|s| s.to_str())?;
            if !ext.eq_ignore_ascii_case("png") {
                return None;
            }
            let stem = p.file_stem()?.to_str()?.to_string();
            Some((stem, p))
        })
        .collect();
    for &want in candidates {
        if let Some(hit) = pngFiles.iter().find(|(s, _)| s == want) {
            return Some(hit.clone());
        }
        if let Some(hit) = pngFiles.iter().find(|(s, _)| s.eq_ignore_ascii_case(want)) {
            return Some(hit.clone());
        }
    }
    None
}

fn readDims(path: &Path) -> (u32, u32) {
    image::ImageReader::open(path)
        .ok()
        .and_then(|r| r.into_dimensions().ok())
        .unwrap_or((0, 0))
}

fn applyLocaleText(dst: &mut ResolvedMenuSettings, loc: Option<&MenuLocaleText>) {
    let Some(loc) = loc else {
        return;
    };
    if loc.selectName.as_deref().is_some_and(|s| !s.is_empty()) {
        dst.selectName = loc.selectName.clone();
    }
    if loc.selectDesc.as_deref().is_some_and(|s| !s.is_empty()) {
        dst.selectDesc = loc.selectDesc.clone();
    }
    if loc.selectQuirks.as_deref().is_some_and(|s| !s.is_empty()) {
        dst.selectQuirks = loc.selectQuirks.clone();
    }
}

fn checkRange(field: &str, value: f32, min: f32, max: f32) -> Result<(), ApiError> {
    if !value.is_finite() || value < min || value > max {
        return Err(ApiError {
            code: "invalid_config".into(),
            message: format!("{}={} out of range [{}, {}]", field, value, min, max),
        });
    }
    Ok(())
}

fn validateSectionRanges(species: &str, sec: &MenuPortraitSection) -> Result<(), ApiError> {
    let checkOpt = |name: &str, val: Option<f32>, min: f32, max: f32| -> Result<(), ApiError> {
        if let Some(v) = val {
            checkRange(&format!("byCharacter.{}.{}", species, name), v, min, max)?;
        }
        Ok(())
    };
    checkOpt("portraitOffsetX", sec.portraitOffsetX, OFFSET_MIN, OFFSET_MAX)?;
    checkOpt("portraitOffsetY", sec.portraitOffsetY, OFFSET_MIN, OFFSET_MAX)?;
    checkOpt("portraitScale", sec.portraitScale, SCALE_MIN, SCALE_MAX)?;
    checkOpt("selectOffsetX", sec.selectOffsetX, OFFSET_MIN, OFFSET_MAX)?;
    checkOpt("selectOffsetY", sec.selectOffsetY, OFFSET_MIN, OFFSET_MAX)?;
    checkOpt("selectScale", sec.selectScale, SCALE_MIN, SCALE_MAX)?;
    checkOpt("titleOffsetX", sec.titleOffsetX, OFFSET_MIN, OFFSET_MAX)?;
    checkOpt("titleOffsetY", sec.titleOffsetY, OFFSET_MIN, OFFSET_MAX)?;
    Ok(())
}

fn clampFinite(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

fn clampOpt(v: Option<f32>, min: f32, max: f32) -> Option<f32> {
    v.filter(|x| x.is_finite()).map(|x| x.clamp(min, max))
}

fn clampConfigOnRead(cfg: &mut MenuPortraitConfig) {
    cfg.portraitOffsetX = clampFinite(cfg.portraitOffsetX, OFFSET_MIN, OFFSET_MAX, 0.0);
    cfg.portraitOffsetY = clampFinite(cfg.portraitOffsetY, OFFSET_MIN, OFFSET_MAX, 0.0);
    cfg.portraitScale = clampFinite(cfg.portraitScale, SCALE_MIN, SCALE_MAX, 1.0);
    cfg.selectOffsetX = clampFinite(cfg.selectOffsetX, OFFSET_MIN, OFFSET_MAX, 0.0);
    cfg.selectOffsetY = clampFinite(cfg.selectOffsetY, OFFSET_MIN, OFFSET_MAX, 0.0);
    cfg.selectScale = clampFinite(cfg.selectScale, SCALE_MIN, SCALE_MAX, 1.0);
    cfg.titleOffsetX = clampFinite(cfg.titleOffsetX, OFFSET_MIN, OFFSET_MAX, 0.0);
    cfg.titleOffsetY = clampFinite(cfg.titleOffsetY, OFFSET_MIN, OFFSET_MAX, 0.0);
}

fn clampSectionOnRead(sec: &mut MenuPortraitSection) {
    sec.portraitOffsetX = clampOpt(sec.portraitOffsetX, OFFSET_MIN, OFFSET_MAX);
    sec.portraitOffsetY = clampOpt(sec.portraitOffsetY, OFFSET_MIN, OFFSET_MAX);
    sec.portraitScale = clampOpt(sec.portraitScale, SCALE_MIN, SCALE_MAX);
    sec.selectOffsetX = clampOpt(sec.selectOffsetX, OFFSET_MIN, OFFSET_MAX);
    sec.selectOffsetY = clampOpt(sec.selectOffsetY, OFFSET_MIN, OFFSET_MAX);
    sec.selectScale = clampOpt(sec.selectScale, SCALE_MIN, SCALE_MAX);
    sec.titleOffsetX = clampOpt(sec.titleOffsetX, OFFSET_MIN, OFFSET_MAX);
    sec.titleOffsetY = clampOpt(sec.titleOffsetY, OFFSET_MIN, OFFSET_MAX);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn tmpDir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "spe_menuPortrait_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn writePng(path: &Path, w: u32, h: u32) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]))
            .save(path)
            .unwrap();
    }

    #[test]
    fn parsesEmbeddedMenuJsonAndDefaults() {
        let raw = String::from_utf8(
            crate::embeddedTemplateBytes("Menu/menu.json").expect("embedded menu.json"),
        )
        .unwrap();
        let cfg = parseMenuPortraitConfig(&raw).expect("parse embedded");
        assert_eq!(cfg.version, 1);
        assert!(cfg.preserveAspect);
        assert!(cfg.selectPreserveAspect);
        assert_eq!(cfg.pointFilter, Some(true));
        assert!(cfg.hideOriginalOutline);
        assert!(cfg.hideOriginalShine);
        assert!(cfg.hideOriginalSelectFrame);
        assert_eq!(cfg.portraitScale, 1.0);
        let resolved = resolveMenuSettings(&cfg, Some("Experiment"), Some("zh-CN"));
        assert!(resolved.selectName.unwrap().contains("Experiment"));
    }

    #[test]
    fn validatesRangesAndRoundTripsSave() {
        let dir = tmpDir("save");
        let mut bad = MenuPortraitConfig::default();
        bad.portraitOffsetX = 4001.0;
        assert_eq!(saveMenuPortraitConfig(&dir, &bad).unwrap_err().code, "invalid_config");

        bad = MenuPortraitConfig::default();
        bad.selectScale = 0.05;
        assert_eq!(saveMenuPortraitConfig(&dir, &bad).unwrap_err().code, "invalid_config");

        bad = MenuPortraitConfig::default();
        bad.byCharacter.insert("Invalid".into(), MenuPortraitSection::default());
        assert_eq!(saveMenuPortraitConfig(&dir, &bad).unwrap_err().code, "invalid_config");

        let mut ok = MenuPortraitConfig::default();
        ok.portraitOffsetX = -120.5;
        ok.portraitScale = 1.25;
        ok.byCharacter.insert(
            "Dune".into(),
            MenuPortraitSection {
                selectScale: Some(1.5),
                selectName: Some("DuneCustom".into()),
                ..Default::default()
            },
        );
        saveMenuPortraitConfig(&dir, &ok).expect("save");
        let loaded = loadMenuPortraitConfig(&dir);
        assert_eq!(loaded, ok);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn probesAllSlotAliasesWithSpeciesPriorityAndRootFallback() {
        let dir = tmpDir("probe");
        writePng(&dir.join("Menu/idle.png"), 12, 16);
        writePng(&dir.join("Menu/blink1.png"), 12, 16);
        writePng(&dir.join("Menu/portrait_blink2.png"), 12, 16);
        writePng(&dir.join("Menu/portrait_outline.png"), 12, 16);
        writePng(&dir.join("Menu/portrait_shine.png"), 12, 16);
        writePng(&dir.join("Menu/card.png"), 8, 8);
        writePng(&dir.join("Menu/selectFrame.png"), 10, 10);
        writePng(&dir.join("Menu/Milky/portrait.png"), 20, 24);
        writePng(&dir.join("Menu/Milky/card_frame.png"), 14, 14);

        let milkyProbes = probeAllMenuSlots(&dir, Some("Milky"));
        assert_eq!(milkyProbes.len(), 7);
        let portrait = milkyProbes.iter().find(|p| p.slot == MenuTextureSlot::Portrait).unwrap();
        assert_eq!(portrait.partName.as_deref(), Some("Milky/portrait"));
        assert!(portrait.fromSpeciesDir);
        assert_eq!((portrait.width, portrait.height), (20, 24));

        let blink1 = milkyProbes.iter().find(|p| p.slot == MenuTextureSlot::Blink1).unwrap();
        assert_eq!(blink1.partName.as_deref(), Some("blink1"));
        assert!(!blink1.fromSpeciesDir);

        let frame = milkyProbes.iter().find(|p| p.slot == MenuTextureSlot::SelectFrame).unwrap();
        assert_eq!(frame.partName.as_deref(), Some("Milky/card_frame"));
        assert!(frame.fromSpeciesDir);

        let rootProbes = probeAllMenuSlots(&dir, None);
        let rootPortrait = rootProbes.iter().find(|p| p.slot == MenuTextureSlot::Portrait).unwrap();
        assert_eq!(rootPortrait.partName.as_deref(), Some("idle"));
        assert!(!rootPortrait.fromSpeciesDir);
        let _ = fs::remove_dir_all(&dir);
    }
}
