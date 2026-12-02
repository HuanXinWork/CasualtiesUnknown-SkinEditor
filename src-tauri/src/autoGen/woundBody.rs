// 医疗面板纯白头/带翼胸廓剪影与空心描边生成（1:1 对齐 SkinSync `SkinAutoArtGenerator.WoundBody`）。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::apiLayer::ApiError;
use crate::imageOps;

use super::palette::{self, roundToInt};

#[derive(Debug, Clone)]
pub struct GeneratedMaskPair {
    pub width: u32,
    pub height: u32,
    pub middleRgba: Vec<u8>,
    pub outlineRgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WingPiece {
    pub x: i32,
    pub y: i32,
    pub rotation: f32,
    pub zOrder: i32,
}

#[derive(Deserialize)]
struct RawWingsFile {
    wingUL: Option<RawWingPiece>,
    wingDL: Option<RawWingPiece>,
    wingUR: Option<RawWingPiece>,
    wingDR: Option<RawWingPiece>,
}

#[derive(Deserialize)]
struct RawWingPiece {
    x: Option<i32>,
    y: Option<i32>,
    rotation: Option<f32>,
    zOrder: Option<i32>,
}

/// 底部 `y = 0` 坐标系的二值掩码缓冲（对齐 Unity `Texture2D` 垂直方向，导出 PNG 前翻转回顶部原点）。
struct MaskGrid {
    w: usize,
    h: usize,
    data: Vec<bool>,
}

impl MaskGrid {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, data: vec![false; w * h] }
    }

    #[inline]
    fn get(&self, x: usize, y: usize) -> bool {
        self.data[y * self.w + x]
    }

    #[inline]
    fn set(&mut self, x: usize, y: usize, val: bool) {
        self.data[y * self.w + x] = val;
    }

    fn fillDisk(&mut self, fx: f32, fy: f32, radius: f32) {
        let r = radius.ceil() as i32;
        let x0 = (fx.floor() as i32 - r).clamp(2, self.w as i32 - 3);
        let x1 = (fx.ceil() as i32 + r).clamp(2, self.w as i32 - 3);
        let y0 = (fy.floor() as i32 - r).clamp(2, self.h as i32 - 3);
        let y1 = (fy.ceil() as i32 + r).clamp(2, self.h as i32 - 3);
        let r2 = radius * radius;
        for y in y0..=y1 {
            let dy = y as f32 - fy;
            let row = (y as usize) * self.w;
            for x in x0..=x1 {
                let dx = x as f32 - fx;
                if dx * dx + dy * dy <= r2 {
                    self.data[row + x as usize] = true;
                }
            }
        }
    }

    fn fillSymmetricEllipseUpper(&mut self, cx: f32, baseY: f32, rx: f32, ry: f32) {
        let yStart = (baseY.floor() as i32 - 1).clamp(2, self.h as i32 - 3);
        let yEnd = (baseY + ry).ceil().clamp(yStart as f32, (self.h as i32 - 3) as f32) as i32;
        let denom = ry.max(1.0);
        for y in yStart..=yEnd {
            let dy = (y as f32 - baseY) / denom;
            if !(-0.1..=1.0).contains(&dy) {
                continue;
            }
            let cdy = dy.max(0.0);
            let span = rx * (1.0 - cdy * cdy).max(0.0).sqrt();
            let x0 = roundToInt(cx - span).clamp(2, self.w as i32 - 3);
            let x1 = roundToInt(cx + span).clamp(2, self.w as i32 - 3);
            let row = (y as usize) * self.w;
            for x in x0..=x1 {
                self.data[row + x as usize] = true;
            }
        }
    }

    fn enforceSymmetryAndCloseHoles(&mut self) {
        if self.w < 5 || self.h < 5 {
            return;
        }
        for y in 2..(self.h - 2) {
            let row = y * self.w;
            for x in 2..(self.w / 2) {
                let mx = self.w - 1 - x;
                let merged = self.data[row + x] || self.data[row + mx];
                self.data[row + x] = merged;
                self.data[row + mx] = merged;
            }
        }
        let copy = self.data.clone();
        for y in 2..(self.h - 2) {
            let row = y * self.w;
            for x in 2..(self.w - 2) {
                if copy[row + x] {
                    continue;
                }
                let n = usize::from(copy[row + x - 1])
                    + usize::from(copy[row + x + 1])
                    + usize::from(copy[(y - 1) * self.w + x])
                    + usize::from(copy[(y + 1) * self.w + x]);
                if n >= 3 {
                    self.data[row + x] = true;
                }
            }
        }
    }

    fn toTopWhiteRgba(&self) -> Vec<u8> {
        bottomMaskToTopWhiteRgba(&self.data, self.w, self.h)
    }
}

/// 对实心掩码做欧氏距离 `dx*dx + dy*dy <= 5` 的空心纯白外环（跳过实心内部），同时供医疗面板组合直绘复用。
pub fn buildOutlineFromSolidMask(solid: &[bool], w: u32, h: u32) -> Vec<u8> {
    let wi = w as usize;
    let hi = h as usize;
    let Some(total) = wi.checked_mul(hi) else {
        return Vec::new();
    };
    if total == 0 || solid.len() < total {
        return vec![0u8; total.saturating_mul(4)];
    }
    let outline = buildOutlineMask(solid, wi, hi, 5);
    let mut rgba = vec![0u8; total * 4];
    for (idx, &on) in outline.iter().enumerate() {
        if on {
            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    rgba
}

/// 基于原版 `WoundView/headMiddle.png` 与皮肤头部剪影特征生成对称纯白头廓与外框（Exp 基准为 `66×69`）。
pub fn buildAutoHeadPair(
    skinDir: &Path,
    species: Option<&str>,
) -> Result<Option<GeneratedMaskPair>, ApiError> {
    let feat = palette::extractHeadFeatures(skinDir, species);
    if !feat.valid {
        return Ok(None);
    }

    let (sw, sh, srcTopRgba) = decodeEmbeddedPng("WoundView/headMiddle.png")?;
    let (outerW, outerH) = decodeEmbeddedPng("WoundView/headoutline.png")
        .map(|(w, h, _)| (w, h))
        .unwrap_or((sw, sh));
    if sw < 16 || sh < 16 {
        return Ok(None);
    }

    let (stock, bounds) = extractBottomMask(&srcTopRgba, sw as usize, sh as usize, 120);
    let Some((minX, maxX, minY, maxY)) = bounds else {
        return Ok(None);
    };
    if maxX <= minX + 6 || maxY <= minY + 6 {
        return Ok(None);
    }

    const PAD_X: usize = 10;
    const PAD_Y: usize = 12;
    let cw = outerW as usize + PAD_X * 2;
    let ch = outerH as usize + PAD_Y * 2;
    let offX = cw.saturating_sub(sw as usize) / 2;
    let offY = ch.saturating_sub(sh as usize) / 2;
    let cx = (cw - 1) as f32 * 0.5;

    let mut mask = MaskGrid::new(cw, ch);
    let headH = maxY - minY + 1;
    let headW = maxX - minX + 1;
    let crownLocalY = (minY + roundToInt(headH as f32 * 0.66).max(0) as usize).min(maxY);

    for y in minY..=crownLocalY {
        for x in minX..=maxX {
            if stock.get(x, y) {
                mask.set(offX + x, offY + y, true);
            }
        }
    }

    let cxInt = roundToInt(cx);
    let mut crownHalfW = 0i32;
    for x in minX..=maxX {
        if stock.get(x, crownLocalY) {
            crownHalfW = crownHalfW.max(((offX + x) as i32 - cxInt).abs());
        }
    }
    if crownHalfW < 6 {
        crownHalfW = 8i32.max(headW as i32 / 2 - 2);
    }

    let domeBaseY = (offY + crownLocalY) as f32;
    let domeH = 5.0f32.max(headH as f32 * 0.20);
    mask.fillSymmetricEllipseUpper(cx, domeBaseY, crownHalfW as f32, domeH);

    let earRootY = domeBaseY + domeH * 0.25;
    let maxSafeEarH = 8.0f32.max((ch as f32 - 5.0) - earRootY);
    let earH = (headH as f32 * (0.28 + feat.earHeightRatio * 0.58)).clamp(8.0, maxSafeEarH);
    let earBaseHalfW = (crownHalfW as f32 * (0.28 + feat.earWidthRatio * 0.36))
        .clamp(4.0, crownHalfW as f32 * 0.48);
    let earCenterOffsetX = crownHalfW as f32 * 0.62;
    let pointedEar = feat.earTipSharpness < 0.62;
    let earTiltOut = if pointedEar { crownHalfW as f32 * 0.36 } else { crownHalfW as f32 * 0.14 };

    stampSymmetricEars(
        &mut mask,
        cx,
        earRootY,
        earCenterOffsetX,
        earBaseHalfW,
        earH,
        earTiltOut,
        pointedEar,
        &feat.earProfile,
    );

    if feat.hasDistinctHorn {
        let hornRootY = domeBaseY + domeH * 0.52;
        let maxSafeHornH = 7.0f32.max((ch as f32 - 6.0) - hornRootY);
        let hornH = (earH * 0.70).clamp(7.0, maxSafeHornH);
        stampSymmetricHorns(&mut mask, cx, hornRootY, crownHalfW as f32 * 0.24, hornH);
    }

    if feat.cheekFlare > 0.08 {
        let cheekY = (offY + minY) as f32 + headH as f32 * 0.36;
        let tuftOut = (headW as f32 * feat.cheekFlare * 0.34).clamp(2.0, 4.5);
        stampSymmetricCheekTufts(&mut mask, cx, cheekY, crownHalfW as f32, tuftOut);
    }

    mask.enforceSymmetryAndCloseHoles();
    let outline = buildOutlineMask(&mask.data, cw, ch, 5);

    Ok(Some(GeneratedMaskPair {
        width: cw as u32,
        height: ch as u32,
        middleRgba: mask.toTopWhiteRgba(),
        outlineRgba: bottomMaskToTopWhiteRgba(&outline, cw, ch),
    }))
}

/// 当皮肤存在 `Wings/wingUL.png` 或 `Wings/wingDL.png` 时，基于 `thoraxMiddle.png` 扩边为 `134×101` 带翼胸廓。
pub fn buildAutoWingedThoraxPair(skinDir: &Path) -> Result<Option<GeneratedMaskPair>, ApiError> {
    let ulPath = findWingFile(skinDir, "wingUL");
    let dlPath = findWingFile(skinDir, "wingDL");
    if ulPath.is_none() && dlPath.is_none() {
        return Ok(None);
    }

    let (sw, sh, srcTopRgba) = decodeEmbeddedPng("WoundView/thoraxMiddle.png")?;
    let (outerW, outerH) = decodeEmbeddedPng("WoundView/thoraxOutline.png")
        .map(|(w, h, _)| (w, h))
        .unwrap_or((sw, sh));
    if sw < 12 || sh < 12 {
        return Ok(None);
    }

    const PAD_X: usize = 48;
    const PAD_Y: usize = 34;
    let swi = sw as usize;
    let shi = sh as usize;
    let cw = outerW as usize + PAD_X * 2;
    let ch = outerH as usize + PAD_Y * 2;
    let offX = cw.saturating_sub(swi) / 2;
    let offY = ch.saturating_sub(shi) / 2;
    let cx = (cw - 1) as f32 * 0.5;

    let (stock, bounds) = extractBottomMask(&srcTopRgba, swi, shi, 120);
    let Some((_, _, minY, maxY)) = bounds else {
        return Ok(None);
    };
    if maxY <= minY + 4 {
        return Ok(None);
    }

    let mut mask = MaskGrid::new(cw, ch);
    for y in 0..shi {
        for x in 0..swi {
            if stock.get(x, y) {
                mask.set(offX + x, offY + y, true);
            }
        }
    }

    let stamped = tryStampRealSkinWings(
        &mut mask,
        cx,
        offY + minY,
        maxY - minY + 1,
        swi,
        skinDir,
        ulPath.as_deref(),
        dlPath.as_deref(),
    );

    if !stamped {
        let shoulderY = (offY + minY) as f32 + (maxY - minY) as f32 * 0.62;
        let torsoHalfW = swi as f32 * 0.30;
        for side in [-1.0f32, 1.0f32] {
            let mut t = 0.0f32;
            while t <= 1.0 {
                let wx = cx + side * (torsoHalfW + t * (PAD_X as f32 - 6.0));
                let wy = shoulderY - t * (PAD_Y as f32 * 0.85) + (t * std::f32::consts::PI).sin() * 5.0;
                mask.fillDisk(wx, wy, lerp(6.0, 1.8, t.powf(0.85)));
                t += 0.025;
            }
        }
    }

    mask.enforceSymmetryAndCloseHoles();
    let outline = buildOutlineMask(&mask.data, cw, ch, 5);

    Ok(Some(GeneratedMaskPair {
        width: cw as u32,
        height: ch as u32,
        middleRgba: mask.toTopWhiteRgba(),
        outlineRgba: bottomMaskToTopWhiteRgba(&outline, cw, ch),
    }))
}

#[allow(clippy::too_many_arguments)]
fn tryStampRealSkinWings(
    mask: &mut MaskGrid,
    cx: f32,
    torsoBottomY: usize,
    torsoH: usize,
    torsoW: usize,
    skinDir: &Path,
    ulPath: Option<&Path>,
    dlPath: Option<&Path>,
) -> bool {
    let ulPx = ulPath.and_then(|p| imageOps::loadPng(p).ok()).filter(|(w, _, _)| *w >= 4);
    let dlPx = dlPath.and_then(|p| imageOps::loadPng(p).ok()).filter(|(w, _, _)| *w >= 4);
    if ulPx.is_none() && dlPx.is_none() {
        return false;
    }

    const TMP_DIM: u32 = 96;
    let mut tmp = vec![0u8; (TMP_DIM * TMP_DIM * 4) as usize];
    let wingsCfg = loadWingsMap(skinDir);

    if let Some((ulW, ulH, ref ulRgba)) = ulPx {
        const UL_ROT: f32 = 18.0;
        imageOps::blitWithRotation(
            &mut tmp, TMP_DIM, TMP_DIM, ulRgba, ulW, ulH, 48, 44, UL_ROT, false,
        );
        if let Some((dlW, dlH, ref dlRgba)) = dlPx {
            let (dlOffX, dlOffY, dlRot) = if let Some(wp) = wingsCfg.get("wingDL") {
                (
                    (wp.x - 2).clamp(-24, 24),
                    (ulH as i32 / 2 + wp.y + 4).clamp(-16, 28),
                    UL_ROT + wp.rotation + 10.0,
                )
            } else {
                (-2, ulH as i32 / 3 + 4, UL_ROT + 10.0)
            };
            let rad = -UL_ROT.to_radians();
            let (c, s) = (rad.cos(), rad.sin());
            let rxOff = roundToInt(dlOffX as f32 * c - dlOffY as f32 * s);
            let ryOff = roundToInt(dlOffX as f32 * s + dlOffY as f32 * c);
            imageOps::blitWithRotation(
                &mut tmp, TMP_DIM, TMP_DIM, dlRgba, dlW, dlH, 48 + rxOff, 44 + ryOff, dlRot, false,
            );
        }
    } else if let Some((dlW, dlH, ref dlRgba)) = dlPx {
        imageOps::blitWithRotation(
            &mut tmp, TMP_DIM, TMP_DIM, dlRgba, dlW, dlH, 48, 48, 14.0, false,
        );
    }

    let tw = TMP_DIM as usize;
    let Some((minX, maxX, minY, maxY)) = findTopAlphaBounds(&tmp, tw, tw, 96) else {
        return false;
    };
    if maxX <= minX + 2 || maxY <= minY + 2 {
        return false;
    }

    let (bw, bh) = (maxX - minX + 1, maxY - minY + 1);
    let fitScale = (48.0 / bw as f32).min(56.0 / bh as f32);
    let dstW = roundToInt(bw as f32 * fitScale).clamp(18, 50) as usize;
    let dstH = roundToInt(bh as f32 * fitScale).clamp(18, 58) as usize;

    let rootOffsetX = roundToInt(torsoW as f32 * 0.24);
    let torsoTopY = torsoBottomY + torsoH - 1;
    let anchorTopY = (torsoTopY as i32 - 1).clamp(dstH as i32 + 3, mask.h as i32 - 4);
    let anchorBottomY = (anchorTopY - dstH as i32 + 1).max(3);
    let cxInt = roundToInt(cx);

    for y in 0..dstH {
        let sy = minY + (bh - 1).min((y * bh) / dstH);
        // tmp 为顶部原点，mask 为底部原点，倒排 dstY 让翼顶紧贴肩线以下。
        let dstY = anchorBottomY + (dstH - 1 - y) as i32;
        if dstY < 3 || dstY >= mask.h as i32 - 3 {
            continue;
        }
        let sRow = sy * tw;
        for x in 0..dstW {
            let sx = minX + (bw - 1).min((x * bw) / dstW);
            if tmp[(sRow + sx) * 4 + 3] < 96 {
                continue;
            }
            let distFromRoot = (dstW - 1 - x) as i32;
            let lx = cxInt - rootOffsetX - distFromRoot;
            let rx = cxInt + rootOffsetX + distFromRoot;
            if lx >= 3 && lx < mask.w as i32 - 3 {
                mask.set(lx as usize, dstY as usize, true);
            }
            if rx >= 3 && rx < mask.w as i32 - 3 {
                mask.set(rx as usize, dstY as usize, true);
            }
        }
    }
    true
}

/// 读取 `<skin>/wings.json`；缺失时使用 `DefaultAssembly` 基准偏移（`wingDL: x=-1, y=-10, rot=0`）。
pub(crate) fn loadWingsMap(skinDir: &Path) -> HashMap<String, WingPiece> {
    let mut map = HashMap::from([
        ("wingUL".to_string(), WingPiece { x: -2, y: -8, rotation: 314.0, zOrder: 5 }),
        ("wingDL".to_string(), WingPiece { x: -1, y: -10, rotation: 0.0, zOrder: 4 }),
        ("wingUR".to_string(), WingPiece { x: -2, y: -9, rotation: 318.0, zOrder: 5 }),
        ("wingDR".to_string(), WingPiece { x: 0, y: -12, rotation: 0.0, zOrder: 4 }),
    ]);

    let Ok(rawText) = fs::read_to_string(skinDir.join("wings.json")) else {
        return map;
    };
    let Ok(parsed) = serde_json::from_str::<RawWingsFile>(&rawText) else {
        return map;
    };

    // 与 SkinSync `WingsConfigLoader.Defaults` 一致：存在 wings.json 时缺省单字段按加载器默认值补齐。
    let merge = |raw: Option<RawWingPiece>, fb: WingPiece| match raw {
        Some(r) => WingPiece {
            x: r.x.unwrap_or(fb.x),
            y: r.y.unwrap_or(fb.y),
            rotation: r.rotation.unwrap_or(fb.rotation),
            zOrder: r.zOrder.unwrap_or(fb.zOrder),
        },
        None => fb,
    };

    map.insert("wingUL".to_string(), merge(parsed.wingUL, WingPiece { x: 1, y: -8, rotation: 314.0, zOrder: 5 }));
    map.insert("wingDL".to_string(), merge(parsed.wingDL, WingPiece { x: 2, y: -10, rotation: 0.0, zOrder: 5 }));
    map.insert("wingUR".to_string(), merge(parsed.wingUR, WingPiece { x: 1, y: -9, rotation: 318.0, zOrder: 5 }));
    map.insert("wingDR".to_string(), merge(parsed.wingDR, WingPiece { x: 3, y: -12, rotation: 0.0, zOrder: 5 }));
    map
}

fn findWingFile(skinDir: &Path, stem: &str) -> Option<PathBuf> {
    let wingsDir = skinDir.join("Wings");
    let direct = wingsDir.join(format!("{}.png", stem));
    if direct.is_file() {
        return Some(direct);
    }
    let want = format!("{}.png", stem);
    fs::read_dir(&wingsDir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        (p.is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case(&want)).then_some(p)
    })
}

fn decodeEmbeddedPng(rel: &str) -> Result<(u32, u32, Vec<u8>), ApiError> {
    let bytes = crate::embeddedTemplateBytes(rel).ok_or_else(|| ApiError {
        code: "template_missing".into(),
        message: format!("embedded template '{}' not found", rel),
    })?;
    let rgba = image::load_from_memory(&bytes)
        .map_err(|e| ApiError {
            code: "decode_failed".into(),
            message: format!("decode embedded '{}': {}", rel, e),
        })?
        .to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
}

fn extractBottomMask(
    topRgba: &[u8],
    w: usize,
    h: usize,
    alphaThresh: u8,
) -> (MaskGrid, Option<(usize, usize, usize, usize)>) {
    let mut grid = MaskGrid::new(w, h);
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for y in 0..h {
        let topRow = (h - 1 - y) * w;
        for x in 0..w {
            if topRgba[(topRow + x) * 4 + 3] >= alphaThresh {
                grid.set(x, y, true);
                bounds = Some(match bounds {
                    None => (x, x, y, y),
                    Some((x0, x1, y0, y1)) => (x0.min(x), x1.max(x), y0.min(y), y1.max(y)),
                });
            }
        }
    }
    (grid, bounds)
}

fn findTopAlphaBounds(
    topRgba: &[u8],
    w: usize,
    h: usize,
    alphaThresh: u8,
) -> Option<(usize, usize, usize, usize)> {
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if topRgba[(row + x) * 4 + 3] >= alphaThresh {
                bounds = Some(match bounds {
                    None => (x, x, y, y),
                    Some((x0, x1, y0, y1)) => (x0.min(x), x1.max(x), y0.min(y), y1.max(y)),
                });
            }
        }
    }
    bounds
}

#[allow(clippy::too_many_arguments)]
fn stampSymmetricEars(
    mask: &mut MaskGrid,
    cx: f32,
    rootY: f32,
    offsetX: f32,
    baseHalfW: f32,
    earH: f32,
    tiltOut: f32,
    pointedEar: bool,
    profile: &[f32; 8],
) {
    let steps = 16i32.max((earH * 2.5).ceil() as i32);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let prof = sampleProfile(profile, t);
        let taper = if pointedEar { (1.0 - t).powf(0.92) } else { (1.0 - t * t).max(0.0).sqrt() };
        let widthFactor = if pointedEar {
            lerp(taper, prof * (1.0 - t * 0.88), 0.35)
        } else {
            lerp(taper, prof, 0.45)
        };
        let halfW = 0.75f32.max(baseHalfW * widthFactor);
        let y = rootY + t * earH;
        let lateral = offsetX + t.powf(0.9) * tiltOut;

        for side in [-1.0f32, 1.0f32] {
            let ex = cx + side * lateral;
            let x0 = roundToInt(ex - halfW).clamp(3, mask.w as i32 - 4);
            let x1 = roundToInt(ex + halfW).clamp(3, mask.w as i32 - 4);
            let iy = roundToInt(y).clamp(3, mask.h as i32 - 4) as usize;
            for x in x0..=x1 {
                mask.set(x as usize, iy, true);
            }
        }
    }
}

fn stampSymmetricHorns(mask: &mut MaskGrid, cx: f32, rootY: f32, baseOffsetX: f32, hornH: f32) {
    let steps = 14i32.max((hornH * 2.5).ceil() as i32);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let rad = lerp(2.8, 0.85, t.powf(0.85));
        let lateral = baseOffsetX + (t * std::f32::consts::PI * 0.65).sin() * 3.8;
        let y = rootY + t * hornH;
        for side in [-1.0f32, 1.0f32] {
            mask.fillDisk(cx + side * lateral, y, rad);
        }
    }
}

fn stampSymmetricCheekTufts(mask: &mut MaskGrid, cx: f32, cheekY: f32, crownHalfW: f32, tuftOut: f32) {
    for side in [-1.0f32, 1.0f32] {
        let mut t = 0.0f32;
        while t <= 1.0 {
            let x = cx + side * (crownHalfW - 2.5 + t * tuftOut);
            let y = cheekY + (1.0 - t) * 1.5 - t * 2.4;
            mask.fillDisk(x, y, lerp(3.2, 1.0, t));
            t += 0.06;
        }
    }
}

fn sampleProfile(profile: &[f32], t: f32) -> f32 {
    if profile.is_empty() {
        return lerp(1.0, 0.2, t);
    }
    let scaled = t.clamp(0.0, 1.0) * (profile.len() - 1) as f32;
    let i0 = scaled.floor() as usize;
    let i1 = (profile.len() - 1).min(i0 + 1);
    lerp(profile[i0], profile[i1], scaled - i0 as f32)
}

fn buildOutlineMask(solid: &[bool], cw: usize, ch: usize, radiusSq: i32) -> Vec<bool> {
    let mut outline = vec![false; cw * ch];
    let r = (radiusSq as f32).sqrt().ceil() as i32;
    let (cwi, chi) = (cw as i32, ch as i32);

    for y in 0..chi {
        let row = (y as usize) * cw;
        let (ny0, ny1) = (0i32.max(y - r), (chi - 1).min(y + r));
        for x in 0..cwi {
            if solid[row + x as usize] {
                continue;
            }
            let (nx0, nx1) = (0i32.max(x - r), (cwi - 1).min(x + r));
            'scan: for ny in ny0..=ny1 {
                let dy = ny - y;
                let nRow = (ny as usize) * cw;
                for nx in nx0..=nx1 {
                    let dx = nx - x;
                    if dx * dx + dy * dy <= radiusSq && solid[nRow + nx as usize] {
                        outline[row + x as usize] = true;
                        break 'scan;
                    }
                }
            }
        }
    }
    outline
}

fn bottomMaskToTopWhiteRgba(mask: &[bool], cw: usize, ch: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; cw * ch * 4];
    for topY in 0..ch {
        let bottomRow = (ch - 1 - topY) * cw;
        let topRow = topY * cw;
        for x in 0..cw {
            if mask[bottomRow + x] {
                rgba[(topRow + x) * 4..(topRow + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    rgba
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}
