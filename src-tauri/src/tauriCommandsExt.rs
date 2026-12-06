// 医疗面板、主菜单立绘、角色台词与自动生成的 23 个扩展 Tauri 命令及共享业务派发层。
#![allow(non_snake_case)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::apiLayer::{partIdKey, ApiError, CoreApi};
use crate::autoGen::{self, AutoGenResult, SuggestedPanelColors};
use crate::dataPaths;
use crate::dialogue::{
    self, DialogueHeaderSettings, DialogueScopeQuery, DialogueSummary,
};
use crate::imageOps;
use crate::layerSidecar;
use crate::menuPortrait::{
    self, MenuPortraitConfig, MenuSlotProbe, MenuTextureSlot,
};
use crate::skinLoader::PartCategory;
use crate::woundComposite::{
    WoundChannel, WoundCompositeResponse, WoundEndStrokeResponse, WoundOkResponse,
    WoundPaintRequest, WoundPaintTool, WoundPoint, WoundSaveResponse,
};
use crate::woundView::{self, WoundViewConfig};

type SharedApi = Arc<CoreApi>;

fn defaultTrue() -> bool {
    true
}

fn toErrString(err: ApiError) -> String {
    serde_json::to_string(&err).unwrap_or_else(|_| err.message)
}

fn resolveSkinDir(skinRoot: &str, skinName: &str, requireExists: bool) -> Result<(PathBuf, PathBuf), ApiError> {
    if !dataPaths::isValidSingleSegment(skinName) {
        return Err(ApiError {
            code: "invalid_name".into(),
            message: format!("invalid skinName: {}", skinName),
        });
    }
    let root = dataPaths::resolveSkinRoot(skinRoot);
    let skinDir = root.join(skinName);
    if requireExists && !skinDir.is_dir() {
        return Err(ApiError {
            code: "skin_not_found".into(),
            message: format!("skin directory not found: {}", skinDir.display()),
        });
    }
    Ok((root, skinDir))
}

/// 批量生成/重置覆写扁平 PNG 后移除对应的旧多图层 sidecar，避免下次单件加载读回过期图层。
fn clearWrittenSidecars(skinDir: &Path, categoryDir: &str, writtenFiles: &[String]) {
    let prefix = format!("{}/", categoryDir);
    for rel in writtenFiles {
        let Some(rest) = rel.strip_prefix(&prefix) else {
            continue;
        };
        let Some(partName) = rest.strip_suffix(".png") else {
            continue;
        };
        let sideDir = layerSidecar::sidecarDir(skinDir, categoryDir, partName);
        if sideDir.exists() {
            let _ = std::fs::remove_dir_all(&sideDir);
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinTargetParams {
    pub skinRoot: String,
    pub skinName: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWoundViewConfigParams {
    pub skinRoot: String,
    pub skinName: String,
    pub config: WoundViewConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundCompositeTargetParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundCompositePaintParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
    pub tool: WoundPaintTool,
    pub channel: WoundChannel,
    pub points: Vec<WoundPoint>,
    pub color: [u8; 4],
    pub radius: u32,
    #[serde(default)]
    pub hardness: Option<u8>,
    #[serde(default)]
    pub lockedPart: Option<String>,
    #[serde(default = "defaultTrue")]
    pub mirror: bool,
    #[serde(default)]
    pub symmetry: Option<imageOps::SymmetrySpec>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundCompositeExpandPartParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
    pub partId: String,
    pub expand: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundCompositeGenerateOutlineParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
    #[serde(default)]
    pub partIds: Option<Vec<String>>,
    #[serde(default = "defaultTrue")]
    pub mirror: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMenuPortraitConfigParams {
    pub skinRoot: String,
    pub skinName: String,
    pub config: MenuPortraitConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadMenuSlotPreviewParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
    pub slot: MenuTextureSlot,
    #[serde(default)]
    pub maxDim: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuSlotPreviewResult {
    pub exists: bool,
    pub relPath: Option<String>,
    pub width: u32,
    pub height: u32,
    pub origWidth: u32,
    pub origHeight: u32,
    pub rgbaB64: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryDialogueSummaryParams {
    pub skinRoot: String,
    pub skinName: String,
    pub query: DialogueScopeQuery,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDialogueHeaderParams {
    pub skinRoot: String,
    pub skinName: String,
    pub settings: DialogueHeaderSettings,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDialogueEntryParams {
    pub skinRoot: String,
    pub skinName: String,
    pub query: DialogueScopeQuery,
    pub key: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDialogueEntryResult {
    pub saved: bool,
    pub removed: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateWoundViewAssetsParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
    #[serde(default)]
    pub overwriteExisting: bool,
    #[serde(default)]
    pub updateColors: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateMenuPortraitsParams {
    pub skinRoot: String,
    pub skinName: String,
    #[serde(default)]
    pub species: Option<String>,
    #[serde(default)]
    pub poseSpecies: Option<String>,
    #[serde(default = "defaultTrue")]
    pub includeMenu: bool,
    #[serde(default = "defaultTrue")]
    pub includeSelect: bool,
    #[serde(default)]
    pub hiRes2x: bool,
    #[serde(default)]
    pub overwriteExisting: bool,
}

pub(crate) fn execLoadWoundViewConfig(params: SkinTargetParams) -> Result<WoundViewConfig, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, false)?;
    Ok(woundView::loadWoundViewConfig(&skinDir))
}

pub(crate) fn execSaveWoundViewConfig(
    params: SaveWoundViewConfigParams,
) -> Result<WoundViewConfig, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, true)?;
    woundView::saveWoundViewConfig(&skinDir, &params.config)?;
    Ok(woundView::loadWoundViewConfig(&skinDir))
}

pub(crate) fn execLoadWoundComposite(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, ApiError> {
    api.woundComposite
        .load(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execWoundCompositeBeginStroke(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundOkResponse, ApiError> {
    api.woundComposite
        .beginStroke(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execWoundCompositePaint(
    api: &CoreApi,
    params: WoundCompositePaintParams,
) -> Result<WoundCompositeResponse, ApiError> {
    let req = WoundPaintRequest {
        tool: params.tool,
        channel: params.channel,
        points: params.points,
        color: params.color,
        radius: params.radius,
        hardness: params.hardness,
        lockedPart: params.lockedPart,
        mirror: params.mirror,
        symmetry: params.symmetry,
    };
    api.woundComposite
        .paint(api, &params.skinRoot, &params.skinName, params.species.as_deref(), req)
}

pub(crate) fn execWoundCompositeEndStroke(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundEndStrokeResponse, ApiError> {
    api.woundComposite
        .endStroke(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execWoundCompositeExpandPart(
    api: &CoreApi,
    params: WoundCompositeExpandPartParams,
) -> Result<WoundCompositeResponse, ApiError> {
    api.woundComposite.expandPart(
        api,
        &params.skinRoot,
        &params.skinName,
        params.species.as_deref(),
        &params.partId,
        params.expand,
    )
}

pub(crate) fn execWoundCompositeGenerateOutline(
    api: &CoreApi,
    params: WoundCompositeGenerateOutlineParams,
) -> Result<WoundCompositeResponse, ApiError> {
    api.woundComposite.generateOutline(
        api,
        &params.skinRoot,
        &params.skinName,
        params.species.as_deref(),
        params.partIds.as_deref(),
        params.mirror,
    )
}

pub(crate) fn execWoundCompositeUndo(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, ApiError> {
    api.woundComposite
        .undo(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execWoundCompositeRedo(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, ApiError> {
    api.woundComposite
        .redo(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execWoundCompositeSave(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundSaveResponse, ApiError> {
    api.woundComposite
        .save(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execWoundCompositeDiscard(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, ApiError> {
    api.woundComposite
        .discard(api, &params.skinRoot, &params.skinName, params.species.as_deref())
}

pub(crate) fn execLoadMenuPortraitConfig(
    params: SkinTargetParams,
) -> Result<MenuPortraitConfig, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, false)?;
    Ok(menuPortrait::loadMenuPortraitConfig(&skinDir))
}

pub(crate) fn execSaveMenuPortraitConfig(
    params: SaveMenuPortraitConfigParams,
) -> Result<MenuPortraitConfig, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, true)?;
    menuPortrait::saveMenuPortraitConfig(&skinDir, &params.config)?;
    Ok(menuPortrait::loadMenuPortraitConfig(&skinDir))
}

pub(crate) fn execProbeMenuSlots(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<Vec<MenuSlotProbe>, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, false)?;
    let mut probes = menuPortrait::probeAllMenuSlots(&skinDir, params.species.as_deref());
    for probe in &mut probes {
        if let Some(ref partName) = probe.partName {
            let pid = partIdKey(&params.skinName, PartCategory::Menu, partName);
            if let Some((w, h, _)) = api.peekSessionImage(&pid) {
                probe.width = w;
                probe.height = h;
            }
        }
    }
    Ok(probes)
}

pub(crate) fn execLoadMenuSlotPreview(
    api: &CoreApi,
    params: LoadMenuSlotPreviewParams,
) -> Result<MenuSlotPreviewResult, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, false)?;
    let probe = menuPortrait::probeMenuSlot(&skinDir, params.species.as_deref(), params.slot);
    let (Some(partName), Some(relPath)) = (probe.partName, probe.relPath) else {
        return Ok(MenuSlotPreviewResult {
            exists: false,
            relPath: None,
            width: 0,
            height: 0,
            origWidth: 0,
            origHeight: 0,
            rgbaB64: String::new(),
        });
    };
    let pid = partIdKey(&params.skinName, PartCategory::Menu, &partName);
    let (origWidth, origHeight, rgba) = match api.peekSessionImage(&pid) {
        Some(mem) => mem,
        None => imageOps::loadPng(&skinDir.join(&relPath))?,
    };
    let (width, height, outRgba) = match params.maxDim {
        Some(limit) if limit > 0 && (origWidth > limit || origHeight > limit) => {
            let scale = (limit as f64) / (origWidth.max(origHeight) as f64);
            let dstW = ((origWidth as f64) * scale).round().max(1.0) as u32;
            let dstH = ((origHeight as f64) * scale).round().max(1.0) as u32;
            (dstW, dstH, imageOps::scaleNearest(&rgba, origWidth, origHeight, dstW, dstH))
        }
        _ => (origWidth, origHeight, rgba),
    };
    Ok(MenuSlotPreviewResult {
        exists: true,
        relPath: Some(relPath),
        width,
        height,
        origWidth,
        origHeight,
        rgbaB64: base64::engine::general_purpose::STANDARD.encode(&outRgba),
    })
}

pub(crate) fn execQueryDialogueSummary(
    params: QueryDialogueSummaryParams,
) -> Result<DialogueSummary, ApiError> {
    let (root, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, true)?;
    dialogue::queryDialogueSummary(&skinDir, Some(&root), &params.query)
}

pub(crate) fn execSaveDialogueHeader(
    params: SaveDialogueHeaderParams,
) -> Result<DialogueHeaderSettings, ApiError> {
    let (_, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, true)?;
    dialogue::saveDialogueHeader(
        &skinDir,
        params.settings.mode,
        &params.settings.textColor,
        &params.settings.fullMouthChars,
        &params.settings.underwaterChars,
    )?;
    Ok(DialogueHeaderSettings {
        version: if params.settings.version == 0 {
            1
        } else {
            params.settings.version
        },
        mode: params.settings.mode,
        textColor: params.settings.textColor.trim().to_string(),
        fullMouthChars: params.settings.fullMouthChars,
        underwaterChars: params.settings.underwaterChars,
    })
}

pub(crate) fn execSaveDialogueEntry(
    params: SaveDialogueEntryParams,
) -> Result<SaveDialogueEntryResult, ApiError> {
    let (root, skinDir) = resolveSkinDir(&params.skinRoot, &params.skinName, true)?;
    let removed = dialogue::saveDialogueEntryWithCatalog(
        &skinDir,
        Some(&root),
        &params.query,
        &params.key,
        &params.lines,
    )?;
    Ok(SaveDialogueEntryResult { saved: true, removed })
}

pub(crate) fn execSuggestWoundPanelColors(
    params: WoundCompositeTargetParams,
) -> Result<SuggestedPanelColors, ApiError> {
    let root = dataPaths::resolveSkinRoot(&params.skinRoot);
    autoGen::suggestWoundPanelColors(&root, &params.skinName, params.species.as_deref())
}

pub(crate) fn execGenerateWoundViewAssets(
    api: &CoreApi,
    params: GenerateWoundViewAssetsParams,
) -> Result<AutoGenResult, ApiError> {
    let root = dataPaths::resolveSkinRoot(&params.skinRoot);
    let res = autoGen::generateWoundViewAssets(
        &root,
        &params.skinName,
        params.species.as_deref(),
        params.overwriteExisting,
        params.updateColors,
    )?;
    clearWrittenSidecars(&root.join(&params.skinName), "WoundView", &res.writtenFiles);
    api.invalidateSessionsByPrefix(&params.skinName, "WoundView");
    api.woundComposite.invalidateSkin(&params.skinName);
    Ok(res)
}

pub(crate) fn execResetWoundViewToExp(
    api: &CoreApi,
    params: WoundCompositeTargetParams,
) -> Result<AutoGenResult, ApiError> {
    let root = dataPaths::resolveSkinRoot(&params.skinRoot);
    let res = autoGen::resetWoundViewToExp(&root, &params.skinName, params.species.as_deref())?;
    clearWrittenSidecars(&root.join(&params.skinName), "WoundView", &res.writtenFiles);
    api.invalidateSessionsByPrefix(&params.skinName, "WoundView");
    api.woundComposite.invalidateSkin(&params.skinName);
    Ok(res)
}

pub(crate) fn execGenerateMenuPortraits(
    api: &CoreApi,
    params: GenerateMenuPortraitsParams,
) -> Result<AutoGenResult, ApiError> {
    let root = dataPaths::resolveSkinRoot(&params.skinRoot);
    let res = autoGen::generateMenuPortraitsWithPose(
        &root,
        &params.skinName,
        params.species.as_deref(),
        params.poseSpecies.as_deref(),
        params.includeMenu,
        params.includeSelect,
        params.hiRes2x,
        params.overwriteExisting,
    )?;
    clearWrittenSidecars(&root.join(&params.skinName), "Menu", &res.writtenFiles);
    api.invalidateSessionsByPrefix(&params.skinName, "Menu");
    Ok(res)
}

#[tauri::command]
pub fn api_loadWoundViewConfig(params: SkinTargetParams) -> Result<WoundViewConfig, String> {
    execLoadWoundViewConfig(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_saveWoundViewConfig(
    params: SaveWoundViewConfigParams,
) -> Result<WoundViewConfig, String> {
    execSaveWoundViewConfig(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_loadWoundComposite(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, String> {
    execLoadWoundComposite(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeBeginStroke(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundOkResponse, String> {
    execWoundCompositeBeginStroke(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositePaint(
    api: State<'_, SharedApi>,
    params: WoundCompositePaintParams,
) -> Result<WoundCompositeResponse, String> {
    execWoundCompositePaint(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeEndStroke(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundEndStrokeResponse, String> {
    execWoundCompositeEndStroke(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeExpandPart(
    api: State<'_, SharedApi>,
    params: WoundCompositeExpandPartParams,
) -> Result<WoundCompositeResponse, String> {
    execWoundCompositeExpandPart(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeGenerateOutline(
    api: State<'_, SharedApi>,
    params: WoundCompositeGenerateOutlineParams,
) -> Result<WoundCompositeResponse, String> {
    execWoundCompositeGenerateOutline(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeUndo(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, String> {
    execWoundCompositeUndo(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeRedo(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, String> {
    execWoundCompositeRedo(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeSave(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundSaveResponse, String> {
    execWoundCompositeSave(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_woundCompositeDiscard(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<WoundCompositeResponse, String> {
    execWoundCompositeDiscard(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_loadMenuPortraitConfig(params: SkinTargetParams) -> Result<MenuPortraitConfig, String> {
    execLoadMenuPortraitConfig(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_saveMenuPortraitConfig(
    params: SaveMenuPortraitConfigParams,
) -> Result<MenuPortraitConfig, String> {
    execSaveMenuPortraitConfig(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_probeMenuSlots(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<Vec<MenuSlotProbe>, String> {
    execProbeMenuSlots(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_loadMenuSlotPreview(
    api: State<'_, SharedApi>,
    params: LoadMenuSlotPreviewParams,
) -> Result<MenuSlotPreviewResult, String> {
    execLoadMenuSlotPreview(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_queryDialogueSummary(
    params: QueryDialogueSummaryParams,
) -> Result<DialogueSummary, String> {
    execQueryDialogueSummary(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_saveDialogueHeader(
    params: SaveDialogueHeaderParams,
) -> Result<DialogueHeaderSettings, String> {
    execSaveDialogueHeader(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_saveDialogueEntry(
    params: SaveDialogueEntryParams,
) -> Result<SaveDialogueEntryResult, String> {
    execSaveDialogueEntry(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_suggestWoundPanelColors(
    params: WoundCompositeTargetParams,
) -> Result<SuggestedPanelColors, String> {
    execSuggestWoundPanelColors(params).map_err(toErrString)
}

#[tauri::command]
pub fn api_generateWoundViewAssets(
    api: State<'_, SharedApi>,
    params: GenerateWoundViewAssetsParams,
) -> Result<AutoGenResult, String> {
    execGenerateWoundViewAssets(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_resetWoundViewToExp(
    api: State<'_, SharedApi>,
    params: WoundCompositeTargetParams,
) -> Result<AutoGenResult, String> {
    execResetWoundViewToExp(&api, params).map_err(toErrString)
}

#[tauri::command]
pub fn api_generateMenuPortraits(
    api: State<'_, SharedApi>,
    params: GenerateMenuPortraitsParams,
) -> Result<AutoGenResult, String> {
    execGenerateMenuPortraits(&api, params).map_err(toErrString)
}
