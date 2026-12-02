// 内置「一键默认生成」引擎（1:1 对齐 SkinSync 调色板、医疗头胸剪影、FK 姿态组装与菜单/选角立绘）。
#![allow(non_snake_case)]

pub mod fkAssembler;
pub mod menuArt;
pub mod palette;
pub mod woundBody;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::apiLayer::ApiError;
use crate::{dataPaths, imageOps};

pub use fkAssembler::{assembleCharacter, AssembledBuffer, FkPoseKind};
pub use menuArt::{
    generateMenuPortraitSet, generateSelectCardPair, GeneratedMenuPortraitSet,
    GeneratedSelectCardPair,
};
pub use palette::{
    analyzeHeadSilhouette, extractHeadFeatures, extractSkinPalette, hasSkinWingTexture,
    parseSpeciesIndex, suggestPanelColors, HeadSilhouetteInfo, SkinPalette, SuggestedPanelColors,
};
pub use woundBody::{
    buildAutoHeadPair, buildAutoWingedThoraxPair, buildOutlineFromSolidMask, GeneratedMaskPair,
};

/// 编译期内嵌的 `exp/WoundView/*.png` 原版 20 张医疗剪影与伤势图清单。
pub const EXP_WOUND_VIEW_FILES: [&str; 20] = [
    "abdomenMiddle.png",
    "abdomenOutline.png",
    "armMiddle.png",
    "armOutline.png",
    "crusMiddle.png",
    "crusOutline.png",
    "disfiguredExpWound.png",
    "eyeGoneExpWound.png",
    "footMiddle.png",
    "footOutline.png",
    "forearmMiddle.png",
    "forearmOutline.png",
    "handMiddle.png",
    "handOutline.png",
    "headMiddle.png",
    "headoutline.png",
    "thighMiddle.png",
    "thighOutline.png",
    "thoraxMiddle.png",
    "thoraxOutline.png",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AutoGenResult {
    pub writtenFiles: Vec<String>,
    pub skippedFiles: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestedColors: Option<SuggestedPanelColors>,
    pub hasWings: bool,
    pub warnings: Vec<String>,
}

/// 根据皮肤头/躯干主毛色推荐医疗面板 4 色配置（无有效贴图时回退原版绿）。
pub fn suggestWoundPanelColors(
    skinRoot: &Path,
    skinName: &str,
    species: Option<&str>,
) -> Result<SuggestedPanelColors, ApiError> {
    let skinDir = resolveSkinDir(skinRoot, skinName)?;
    let (_, canonicalSpecies) = resolveSpeciesTarget(species)?;
    let pal = palette::extractSkinPalette(&skinDir, canonicalSpecies);
    Ok(palette::suggestPanelColors(&pal))
}

/// 一键生成医疗面板头廓/外框（及带翼皮肤的胸廓/外框），可选同步更新 `WoundView/woundview.json` 配色。
pub fn generateWoundViewAssets(
    skinRoot: &Path,
    skinName: &str,
    species: Option<&str>,
    overwriteExisting: bool,
    updateColors: bool,
) -> Result<AutoGenResult, ApiError> {
    let skinDir = resolveSkinDir(skinRoot, skinName)?;
    let (subDir, canonicalSpecies) = resolveSpeciesTarget(species)?;
    let (targetDir, relPrefix) = resolveCategoryTarget(&skinDir, "WoundView", subDir);

    let mut result = AutoGenResult {
        writtenFiles: Vec::new(),
        skippedFiles: Vec::new(),
        suggestedColors: None,
        hasWings: false,
        warnings: Vec::new(),
    };

    match woundBody::buildAutoHeadPair(&skinDir, canonicalSpecies)? {
        Some(head) => {
            writePngSlot(
                &targetDir,
                &relPrefix,
                "headMiddle.png",
                head.width,
                head.height,
                &head.middleRgba,
                overwriteExisting,
                &mut result,
            )?;
            writePngSlot(
                &targetDir,
                &relPrefix,
                "headoutline.png",
                head.width,
                head.height,
                &head.outlineRgba,
                overwriteExisting,
                &mut result,
            )?;
        }
        None => {
            result.warnings.push("未检测到有效头部贴图，已跳过 headMiddle/headoutline 生成".into());
        }
    }

    if let Some(thorax) = woundBody::buildAutoWingedThoraxPair(&skinDir)? {
        result.hasWings = true;
        writePngSlot(
            &targetDir,
            &relPrefix,
            "thoraxMiddle.png",
            thorax.width,
            thorax.height,
            &thorax.middleRgba,
            overwriteExisting,
            &mut result,
        )?;
        writePngSlot(
            &targetDir,
            &relPrefix,
            "thoraxOutline.png",
            thorax.width,
            thorax.height,
            &thorax.outlineRgba,
            overwriteExisting,
            &mut result,
        )?;
    }

    if updateColors {
        let pal = palette::extractSkinPalette(&skinDir, canonicalSpecies);
        let suggested = palette::suggestPanelColors(&pal);
        upsertWoundViewColors(&skinDir, subDir, &suggested)?;
        result.writtenFiles.push("WoundView/woundview.json".to_string());
        result.suggestedColors = Some(suggested);
    }

    Ok(result)
}

/// 从编译期内嵌 `exp/WoundView/*.png` 无损恢复 20 张原版医疗剪影贴图。
pub fn resetWoundViewToExp(
    skinRoot: &Path,
    skinName: &str,
    species: Option<&str>,
) -> Result<AutoGenResult, ApiError> {
    let skinDir = resolveSkinDir(skinRoot, skinName)?;
    let (subDir, _) = resolveSpeciesTarget(species)?;
    let (targetDir, relPrefix) = resolveCategoryTarget(&skinDir, "WoundView", subDir);

    let mut result = AutoGenResult {
        writtenFiles: Vec::with_capacity(EXP_WOUND_VIEW_FILES.len()),
        skippedFiles: Vec::new(),
        suggestedColors: None,
        hasWings: palette::hasSkinWingTexture(&skinDir),
        warnings: Vec::new(),
    };

    for fileName in EXP_WOUND_VIEW_FILES {
        let rel = format!("WoundView/{}", fileName);
        let bytes = crate::embeddedTemplateBytes(&rel).ok_or_else(|| ApiError {
            code: "template_missing".into(),
            message: format!("embedded template '{}' not found", rel),
        })?;
        let dst = targetDir.join(fileName);
        dataPaths::atomicWrite(&dst, &bytes).map_err(|e| ApiError {
            code: "io_failed".into(),
            message: format!("write {} failed: {}", dst.display(), e),
        })?;
        result.writtenFiles.push(format!("{}/{}", relPrefix, fileName));
    }

    Ok(result)
}

/// 一键生成主菜单 3 帧眨眼立绘、描边与选角卡/白框（通用根默认采用 Experiment 姿态）。
pub fn generateMenuPortraits(
    skinRoot: &Path,
    skinName: &str,
    species: Option<&str>,
    includeMenu: bool,
    includeSelect: bool,
    hiRes2x: bool,
    overwriteExisting: bool,
) -> Result<AutoGenResult, ApiError> {
    generateMenuPortraitsWithPose(
        skinRoot,
        skinName,
        species,
        None,
        includeMenu,
        includeSelect,
        hiRes2x,
        overwriteExisting,
    )
}

/// 与 `generateMenuPortraits` 相同，额外允许在写入 `Menu/` 通用根时显式指定姿态物种 `poseSpecies`。
#[allow(clippy::too_many_arguments)]
pub fn generateMenuPortraitsWithPose(
    skinRoot: &Path,
    skinName: &str,
    species: Option<&str>,
    poseSpecies: Option<&str>,
    includeMenu: bool,
    includeSelect: bool,
    hiRes2x: bool,
    overwriteExisting: bool,
) -> Result<AutoGenResult, ApiError> {
    let skinDir = resolveSkinDir(skinRoot, skinName)?;
    let (subDir, canonicalSpecies) = resolveSpeciesTarget(species)?;
    let (_, poseOverride) = resolveSpeciesTarget(poseSpecies)?;
    let effectivePoseSpecies = poseOverride.or(canonicalSpecies);
    let (targetDir, relPrefix) = resolveCategoryTarget(&skinDir, "Menu", subDir);

    let mut result = AutoGenResult {
        writtenFiles: Vec::new(),
        skippedFiles: Vec::new(),
        suggestedColors: None,
        hasWings: palette::hasSkinWingTexture(&skinDir),
        warnings: Vec::new(),
    };

    if includeMenu {
        match menuArt::generateMenuPortraitSet(&skinDir, effectivePoseSpecies, hiRes2x)? {
            Some(set) => {
                for (name, pixels) in [
                    ("portrait.png", &set.portrait),
                    ("portrait_blink1.png", &set.portraitBlink1),
                    ("portrait_blink2.png", &set.portraitBlink2),
                    ("outline.png", &set.outline),
                ] {
                    writePngSlot(
                        &targetDir,
                        &relPrefix,
                        name,
                        set.width,
                        set.height,
                        pixels,
                        overwriteExisting,
                        &mut result,
                    )?;
                }
            }
            None => {
                result.warnings.push("角色组装无有效像素，已跳过主菜单立绘生成".into());
            }
        }
    }

    if includeSelect {
        match menuArt::generateSelectCardPair(&skinDir, effectivePoseSpecies)? {
            Some(pair) => {
                writePngSlot(
                    &targetDir,
                    &relPrefix,
                    "select.png",
                    pair.width,
                    pair.height,
                    &pair.selectRgba,
                    overwriteExisting,
                    &mut result,
                )?;
                writePngSlot(
                    &targetDir,
                    &relPrefix,
                    "select_frame.png",
                    pair.width,
                    pair.height,
                    &pair.selectFrameRgba,
                    overwriteExisting,
                    &mut result,
                )?;
            }
            None => {
                result.warnings.push("角色组装无有效像素，已跳过选角卡与白框生成".into());
            }
        }
    }

    Ok(result)
}

fn resolveSkinDir(skinRoot: &Path, skinName: &str) -> Result<PathBuf, ApiError> {
    if !dataPaths::isValidSingleSegment(skinName) {
        return Err(ApiError {
            code: "invalid_name".into(),
            message: format!("invalid skinName: {}", skinName),
        });
    }
    let dir = skinRoot.join(skinName);
    if !dir.is_dir() {
        return Err(ApiError {
            code: "skin_not_found".into(),
            message: format!("skin directory not found: {}", dir.display()),
        });
    }
    Ok(dir)
}

/// 解析物种目标：`None`/`""`/`"common"` 落根目录；`Experiment`/`Milky`/`Dune` 落对应一级子目录。
fn resolveSpeciesTarget(
    species: Option<&str>,
) -> Result<(Option<&'static str>, Option<&'static str>), ApiError> {
    let Some(raw) = species else {
        return Ok((None, None));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("common") {
        return Ok((None, None));
    }
    if trimmed.eq_ignore_ascii_case("experiment") {
        Ok((Some("Experiment"), Some("Experiment")))
    } else if trimmed.eq_ignore_ascii_case("milky") {
        Ok((Some("Milky"), Some("Milky")))
    } else if trimmed.eq_ignore_ascii_case("dune") {
        Ok((Some("Dune"), Some("Dune")))
    } else {
        Err(ApiError {
            code: "invalid_species".into(),
            message: format!(
                "unsupported species '{}': expected common, Experiment, Milky or Dune",
                raw
            ),
        })
    }
}

fn resolveCategoryTarget(
    skinDir: &Path,
    category: &str,
    subDir: Option<&'static str>,
) -> (PathBuf, String) {
    match subDir {
        Some(sp) => (skinDir.join(category).join(sp), format!("{}/{}", category, sp)),
        None => (skinDir.join(category), category.to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn writePngSlot(
    targetDir: &Path,
    relPrefix: &str,
    fileName: &str,
    width: u32,
    height: u32,
    pixels: &[u8],
    overwriteExisting: bool,
    result: &mut AutoGenResult,
) -> Result<(), ApiError> {
    let dst = targetDir.join(fileName);
    let rel = format!("{}/{}", relPrefix, fileName);
    if !overwriteExisting && dst.exists() {
        result.skippedFiles.push(rel);
        return Ok(());
    }
    imageOps::savePng(&dst, width, height, pixels)?;
    result.writtenFiles.push(rel);
    Ok(())
}

/// 原地合并 `WoundView/woundview.json` 的面板配色字段，保留既有物种标签与多语言配置。
fn upsertWoundViewColors(
    skinDir: &Path,
    speciesSubDir: Option<&'static str>,
    colors: &SuggestedPanelColors,
) -> Result<(), ApiError> {
    let path = skinDir.join("WoundView").join("woundview.json");
    let mut rootObj: Map<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("version".into(), json!(1));
            m.insert("coloredMuscleDamageTint".into(), json!(true));
            m
        });

    let applyFour = |obj: &mut Map<String, Value>| {
        obj.insert("panelColor".into(), Value::String(colors.panelColor.clone()));
        obj.insert(
            "panelAccentColor".into(),
            Value::String(colors.panelAccentColor.clone()),
        );
        obj.insert("panelTextColor".into(), Value::String(colors.panelTextColor.clone()));
        obj.insert(
            "panelCritTextColor".into(),
            Value::String(colors.panelCritTextColor.clone()),
        );
    };

    if let Some(sp) = speciesSubDir {
        let byCharVal = rootObj
            .entry("byCharacter".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !byCharVal.is_object() {
            *byCharVal = Value::Object(Map::new());
        }
        let byCharObj = byCharVal.as_object_mut().unwrap();
        let spVal = byCharObj
            .entry(sp.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !spVal.is_object() {
            *spVal = Value::Object(Map::new());
        }
        applyFour(spVal.as_object_mut().unwrap());
    } else {
        applyFour(&mut rootObj);
    }

    let bytes = serde_json::to_vec_pretty(&Value::Object(rootObj)).map_err(|e| ApiError {
        code: "encode_failed".into(),
        message: format!("serialize woundview.json: {}", e),
    })?;
    dataPaths::atomicWrite(&path, &bytes).map_err(|e| ApiError {
        code: "io_failed".into(),
        message: format!("write {} failed: {}", path.display(), e),
    })
}
