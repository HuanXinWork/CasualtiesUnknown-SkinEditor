// 医疗面板组合直绘引擎：在 264×248 T-Pose 组合画布上直接绘制并路由回各部位拆件 PNG。
#![allow(non_snake_case)]

mod session;
mod symmetry;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::apiLayer::{partIdKey, ApiError, CoreApi};
use crate::dataPaths;
use crate::imageOps;
use crate::layerSidecar;
use crate::skinLoader::{canonicalSpeciesName, PartCategory};
use crate::woundView::WOUND_LAYOUT;

use session::{WoundBuffer, WoundCompositeSession};

pub const COMP_W: u32 = 264;
pub const COMP_H: u32 = 248;
pub const COMP_CX: f32 = 132.0;
pub const COMP_CY: f32 = 124.0;
pub const MAX_UNDO_STEPS: usize = 50;

pub const OVERLAY_DISFIGURED: &str = "disfiguredExpWound";
pub const OVERLAY_EYE_GONE: &str = "eyeGoneExpWound";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WoundPaintTool {
    Brush,
    SoftBrush,
    Eraser,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WoundChannel {
    Middle,
    Outline,
    Disfigured,
    #[serde(alias = "eyeGone")]
    Eyegone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundBufferPatch {
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub rgbaB64: String,
    pub colored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundPartState {
    pub id: String,
    pub midName: String,
    pub outName: String,
    pub width: u32,
    pub height: u32,
    pub baseW: u32,
    pub baseH: u32,
    pub expandW: Option<u32>,
    pub expandH: Option<u32>,
    pub expanded: bool,
    pub cx: f32,
    pub cy: f32,
    pub paired: bool,
    pub zOrder: i32,
    pub colored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundCompositeResponse {
    pub sessionKey: String,
    pub canvasWidth: u32,
    pub canvasHeight: u32,
    pub centerX: f32,
    pub centerY: f32,
    pub parts: Vec<WoundPartState>,
    pub buffers: Vec<WoundBufferPatch>,
    pub dirtyFiles: Vec<String>,
    pub canUndo: bool,
    pub canRedo: bool,
    pub hitPart: Option<String>,
    pub hitLocalX: Option<u32>,
    pub hitLocalY: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundOkResponse {
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundEndStrokeResponse {
    pub canUndo: bool,
    pub canRedo: bool,
    pub dirtyFiles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WoundSaveResponse {
    pub savedFiles: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct WoundPaintRequest {
    pub tool: WoundPaintTool,
    pub channel: WoundChannel,
    pub points: Vec<WoundPoint>,
    pub color: [u8; 4],
    pub radius: u32,
    pub hardness: Option<u8>,
    pub lockedPart: Option<String>,
    pub mirror: bool,
    pub symmetry: Option<imageOps::SymmetrySpec>,
}

#[derive(Default)]
pub struct WoundCompositeStore {
    sessions: Mutex<HashMap<String, WoundCompositeSession>>,
}

impl WoundCompositeStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidateSkin(&self, skinName: &str) {
        let prefix = format!("{}::", skinName);
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|k, _| !k.starts_with(&prefix));
    }

    pub fn invalidateAll(&self) {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }

    /// 加载或复用组合会话；若已有脏改动则保留未保存笔触，若干净或目录变化则重读最新单件会话/磁盘基线。
    pub fn load(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundCompositeResponse, ApiError> {
        let (skinDir, sp, key) = resolveTarget(skinRoot, skinName, species)?;
        {
            let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = guard.get(&key) {
                if existing.skinDir == skinDir && !existing.dirtyFiles.is_empty() {
                    return Ok(existing.buildFullResponse());
                }
            }
        }
        // 在锁外完成单件会话探查与磁盘解码，彻底规避与 `CoreApi.sessions` 交叉加锁死锁。
        let fresh = buildFreshSession(api, &skinDir, skinName, sp, key.clone());
        let resp = fresh.buildFullResponse();
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(key, fresh);
        Ok(resp)
    }

    pub fn discard(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundCompositeResponse, ApiError> {
        let (skinDir, sp, key) = resolveTarget(skinRoot, skinName, species)?;
        let fresh = buildFreshSession(api, &skinDir, skinName, sp, key.clone());
        let resp = fresh.buildFullResponse();
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(key, fresh);
        Ok(resp)
    }

    pub fn beginStroke(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundOkResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| {
            session.beginStroke();
            Ok(WoundOkResponse { ok: true })
        })
    }

    pub fn endStroke(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundEndStrokeResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| {
            session.finalizeStroke();
            Ok(WoundEndStrokeResponse {
                canUndo: !session.undoStack.is_empty(),
                canRedo: !session.redoStack.is_empty(),
                dirtyFiles: session.dirtyFiles.iter().cloned().collect(),
            })
        })
    }

    pub fn paint(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
        req: WoundPaintRequest,
    ) -> Result<WoundCompositeResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| {
            Ok(session.applyPaint(&req))
        })
    }

    pub fn expandPart(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
        partId: &str,
        expand: bool,
    ) -> Result<WoundCompositeResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| {
            session.expandPart(partId, expand)
        })
    }

    pub fn generateOutline(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
        partIds: Option<&[String]>,
        mirror: bool,
    ) -> Result<WoundCompositeResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| {
            session.generateOutline(partIds, mirror)
        })
    }

    pub fn undo(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundCompositeResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| Ok(session.undo()))
    }

    pub fn redo(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundCompositeResponse, ApiError> {
        self.withSessionMut(api, skinRoot, skinName, species, |session| Ok(session.redo()))
    }

    pub fn save(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
    ) -> Result<WoundSaveResponse, ApiError> {
        let (skinDir, sp, key) = resolveTarget(skinRoot, skinName, species)?;
        let toWrite: Vec<(String, WoundBuffer)> = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.get_mut(&key) else {
                return Ok(WoundSaveResponse {
                    savedFiles: Vec::new(),
                });
            };
            session.finalizeStroke();
            session
                .dirtyFiles
                .iter()
                .filter_map(|k| session.buffers.get(k).map(|b| (k.clone(), b.clone())))
                .collect()
        };

        if toWrite.is_empty() {
            return Ok(WoundSaveResponse {
                savedFiles: Vec::new(),
            });
        }

        let (targetDir, relPrefix) = match sp {
            Some(s) => (skinDir.join("WoundView").join(s), format!("WoundView/{}", s)),
            None => (skinDir.join("WoundView"), "WoundView".to_string()),
        };

        let mut savedFiles = Vec::with_capacity(toWrite.len());
        for (stem, buf) in &toWrite {
            let dst = targetDir.join(format!("{}.png", stem));
            imageOps::savePng(&dst, buf.width, buf.height, &buf.pixels)?;
            // 组合模式直接覆写扁平 PNG，顺带清理旧单件多图层 sidecar，防止下次单件打开读到过时图层。
            let partName = match sp {
                Some(s) => format!("{}/{}", s, stem),
                None => stem.clone(),
            };
            let sideDir = layerSidecar::sidecarDir(&skinDir, "WoundView", &partName);
            if sideDir.exists() {
                let _ = fs::remove_dir_all(&sideDir);
            }
            savedFiles.push(format!("{}/{}.png", relPrefix, stem));
        }

        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(session) = guard.get_mut(&key) {
                session.dirtyFiles.clear();
                session.savedSeq = session.currentSeq;
            }
        }
        // 在释放组合锁之后失效单件会话缓存，避免双向加锁顺序冲突。
        api.invalidateSessionsByPrefix(skinName, "WoundView");
        Ok(WoundSaveResponse { savedFiles })
    }

    fn withSessionMut<T>(
        &self,
        api: &CoreApi,
        skinRoot: &str,
        skinName: &str,
        species: Option<&str>,
        op: impl FnOnce(&mut WoundCompositeSession) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let (skinDir, sp, key) = resolveTarget(skinRoot, skinName, species)?;
        let needsLoad = {
            let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            !matches!(guard.get(&key), Some(s) if s.skinDir == skinDir)
        };
        if needsLoad {
            let fresh = buildFreshSession(api, &skinDir, skinName, sp, key.clone());
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let stillNeeds = !matches!(guard.get(&key), Some(s) if s.skinDir == skinDir);
            if stillNeeds {
                guard.insert(key.clone(), fresh);
            }
        }
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let session = guard.get_mut(&key).ok_or_else(|| ApiError {
            code: "not_loaded".into(),
            message: format!("wound composite session {} not loaded", key),
        })?;
        op(session)
    }
}

pub fn hasColoredPixels(rgba: &[u8]) -> bool {
    rgba.chunks_exact(4)
        .any(|px| px[3] >= 128 && (px[0] != px[1] || px[1] != px[2]))
}

pub(crate) fn slotTopLeft(slotCx: f32, slotCy: f32, w: u32, h: u32) -> (i32, i32) {
    let x = (COMP_CX + slotCx - (w as f32) * 0.5).round() as i32;
    let y = (COMP_CY + slotCy - (h as f32) * 0.5).round() as i32;
    (x, y)
}

pub(self) fn encodePatch(key: &str, buf: &WoundBuffer) -> WoundBufferPatch {
    WoundBufferPatch {
        key: key.to_string(),
        width: buf.width,
        height: buf.height,
        rgbaB64: base64::engine::general_purpose::STANDARD.encode(&buf.pixels),
        colored: hasColoredPixels(&buf.pixels),
    }
}

fn normalizeSpecies(species: Option<&str>) -> Result<Option<&'static str>, ApiError> {
    let Some(raw) = species else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("common") {
        return Ok(None);
    }
    canonicalSpeciesName(trimmed)
        .map(Some)
        .ok_or_else(|| ApiError {
            code: "invalid_species".into(),
            message: format!("unsupported species: '{}'", raw),
        })
}

fn resolveTarget(
    skinRoot: &str,
    skinName: &str,
    species: Option<&str>,
) -> Result<(PathBuf, Option<&'static str>, String), ApiError> {
    if !dataPaths::isValidSingleSegment(skinName) {
        return Err(ApiError {
            code: "invalid_name".into(),
            message: format!("invalid skinName: {}", skinName),
        });
    }
    let root = dataPaths::resolveSkinRoot(skinRoot);
    let skinDir = root.join(skinName);
    if !skinDir.is_dir() {
        return Err(ApiError {
            code: "skin_not_found".into(),
            message: format!("skin directory not found: {}", skinDir.display()),
        });
    }
    let sp = normalizeSpecies(species)?;
    let key = format!("{}::{}", skinName, sp.unwrap_or("common"));
    Ok((skinDir, sp, key))
}

fn buildFreshSession(
    api: &CoreApi,
    skinDir: &Path,
    skinName: &str,
    species: Option<&'static str>,
    sessionKey: String,
) -> WoundCompositeSession {
    let mut buffers = BTreeMap::new();
    for layout in WOUND_LAYOUT {
        for stem in [layout.midName, layout.outName] {
            let buf = loadStemWithFallback(api, skinDir, skinName, species, stem, layout.baseW, layout.baseH);
            buffers.insert(stem.to_string(), buf);
        }
        if layout.paired {
            for baseStem in [layout.midName, layout.outName] {
                let rStem = format!("{}R", baseStem);
                if let Some(buf) = loadOptionalStem(api, skinDir, skinName, species, &rStem) {
                    buffers.insert(rStem, buf);
                }
            }
        }
    }
    let headLayout = WOUND_LAYOUT
        .iter()
        .find(|p| p.id == "head")
        .unwrap_or(&WOUND_LAYOUT[0]);
    for overlay in [OVERLAY_DISFIGURED, OVERLAY_EYE_GONE] {
        let buf = loadStemWithFallback(
            api,
            skinDir,
            skinName,
            species,
            overlay,
            headLayout.baseW,
            headLayout.baseH,
        );
        buffers.insert(overlay.to_string(), buf);
    }
    WoundCompositeSession::new(sessionKey, skinDir.to_path_buf(), buffers)
}

fn loadOptionalStem(
    api: &CoreApi,
    skinDir: &Path,
    skinName: &str,
    species: Option<&str>,
    stem: &str,
) -> Option<WoundBuffer> {
    let wvDir = skinDir.join("WoundView");
    if let Some(sp) = species {
        let spPartId = partIdKey(skinName, PartCategory::WoundView, &format!("{}/{}", sp, stem));
        if let Some((width, height, pixels)) = api.peekSessionImage(&spPartId) {
            return Some(WoundBuffer { width, height, pixels });
        }
        if let Some(buf) = loadDiskPngCaseInsensitive(&wvDir.join(sp), stem) {
            return Some(buf);
        }
    }
    let rootPartId = partIdKey(skinName, PartCategory::WoundView, stem);
    if let Some((width, height, pixels)) = api.peekSessionImage(&rootPartId) {
        return Some(WoundBuffer { width, height, pixels });
    }
    loadDiskPngCaseInsensitive(&wvDir, stem)
}

fn loadStemWithFallback(
    api: &CoreApi,
    skinDir: &Path,
    skinName: &str,
    species: Option<&str>,
    stem: &str,
    fallbackW: u32,
    fallbackH: u32,
) -> WoundBuffer {
    if let Some(buf) = loadOptionalStem(api, skinDir, skinName, species, stem) {
        return buf;
    }
    if let Some(bytes) = crate::embeddedTemplateBytes(&format!("WoundView/{}.png", stem)) {
        if let Ok(img) = image::load_from_memory(&bytes) {
            let rgba = img.to_rgba8();
            let (width, height) = rgba.dimensions();
            return WoundBuffer {
                width,
                height,
                pixels: rgba.into_raw(),
            };
        }
    }
    WoundBuffer {
        width: fallbackW,
        height: fallbackH,
        pixels: vec![0u8; (fallbackW as usize) * (fallbackH as usize) * 4],
    }
}

fn loadDiskPngCaseInsensitive(dir: &Path, stem: &str) -> Option<WoundBuffer> {
    if !dir.is_dir() {
        return None;
    }
    let exact = dir.join(format!("{}.png", stem));
    if exact.is_file() {
        if let Ok((width, height, pixels)) = imageOps::loadPng(&exact) {
            return Some(WoundBuffer { width, height, pixels });
        }
    }
    let want = format!("{}.png", stem);
    let hit = fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let p = entry.path();
        (p.is_file() && entry.file_name().to_string_lossy().eq_ignore_ascii_case(&want))
            .then_some(p)
    })?;
    let (width, height, pixels) = imageOps::loadPng(&hit).ok()?;
    Some(WoundBuffer { width, height, pixels })
}

pub(self) fn blendSoftOver(dst: [u8; 4], color: [u8; 4], cov: u8) -> [u8; 4] {
    let srcA = (color[3] as u32 * cov as u32 + 127) / 255;
    if srcA == 0 {
        return dst;
    }
    let dstFactor = (dst[3] as u32 * (255 - srcA) + 127) / 255;
    let outA = srcA + dstFactor;
    if outA == 0 {
        return [0, 0, 0, 0];
    }
    let half = outA / 2;
    [
        (((color[0] as u32 * srcA + dst[0] as u32 * dstFactor) + half) / outA).min(255) as u8,
        (((color[1] as u32 * srcA + dst[1] as u32 * dstFactor) + half) / outA).min(255) as u8,
        (((color[2] as u32 * srcA + dst[2] as u32 * dstFactor) + half) / outA).min(255) as u8,
        outA.min(255) as u8,
    ]
}

pub(self) fn expandPolyline(points: &[WoundPoint]) -> Vec<(i32, i32)> {
    let clampCoord = |v: i32, limit: u32| v.clamp(-64, limit as i32 + 64);
    let mut out = Vec::new();
    if points.is_empty() {
        return out;
    }
    out.push((clampCoord(points[0].x, COMP_W), clampCoord(points[0].y, COMP_H)));
    for pair in points.windows(2) {
        let a = (clampCoord(pair[0].x, COMP_W), clampCoord(pair[0].y, COMP_H));
        let b = (clampCoord(pair[1].x, COMP_W), clampCoord(pair[1].y, COMP_H));
        let mut first = true;
        walkBresenham(a.0, a.1, b.0, b.1, |x, y| {
            if first {
                first = false;
                return;
            }
            out.push((x, y));
        });
    }
    out
}

fn walkBresenham(x0: i32, y0: i32, x1: i32, y1: i32, mut visit: impl FnMut(i32, i32)) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        visit(x, y);
        if x == x1 && y == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            if x == x1 {
                break;
            }
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            if y == y1 {
                break;
            }
            err += dx;
            y += sy;
        }
    }
}
