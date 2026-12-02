// 皮肤调色板提取、医疗面板配色推荐与头部剪影特征分析（1:1 对齐 SkinSync `SkinPaletteExtractor`）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::imageOps;

const HEAD_CANDIDATES: [&[&str]; 3] = [
    &["experimentHead", "experimentHeadBack", "head"],
    &["milkyHead", "milkyHeadBack", "experimentHead", "head"],
    &["duneHead", "duneHeadBack", "experimentHead", "head"],
];

const BODY_CANDIDATES: [&[&str]; 3] = [
    &["experimentUpTorso", "experimenttorso", "experimentDownTorso", "experimentThigh", "upTorso"],
    &["milkytorso", "milkyUpTorso", "milkyDownTorso", "experimentUpTorso", "upTorso"],
    &["duneUpTorso", "duneDownTorso", "experimentUpTorso", "upTorso"],
];

const TAIL_CANDIDATES: [&[&str]; 3] = [
    &["experimentTail", "tail"],
    &["milkyTail", "experimentTail", "tail"],
    &["duneTail", "experimentTail", "tail"],
];

const EYE_CANDIDATES: [&[&str]; 3] = [
    &["experimentEyeOpen", "eyeOpen"],
    &["milkyEyeOpen", "experimentEyeOpen", "eyeOpen"],
    &["duneEyeOpen", "experimentEyeOpen", "eyeOpen"],
];

const DEFAULT_EAR_PROFILE: [f32; 8] = [1.0, 0.96, 0.90, 0.82, 0.72, 0.58, 0.40, 0.20];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkinPalette {
    pub hasValidPalette: bool,
    pub primaryFur: [f32; 3],
    pub shadowFur: [f32; 3],
    pub secondaryFur: [f32; 3],
    pub accentColor: [f32; 3],
    pub eyeColor: [f32; 3],
    pub hasWings: bool,
}

impl Default for SkinPalette {
    fn default() -> Self {
        Self {
            hasValidPalette: false,
            primaryFur: [0.35, 0.45, 0.65],
            shadowFur: [0.16, 0.22, 0.36],
            secondaryFur: [0.88, 0.88, 0.90],
            accentColor: [0.95, 0.55, 0.25],
            eyeColor: [0.95, 0.68, 0.22],
            hasWings: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SuggestedPanelColors {
    pub hasValidPalette: bool,
    pub panelColor: String,
    pub panelAccentColor: String,
    pub panelTextColor: String,
    pub panelCritTextColor: String,
    pub primaryFurHex: String,
    pub hasWings: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HeadSilhouetteInfo {
    pub valid: bool,
    pub hasWings: bool,
    pub earHeightRatio: f32,
    pub earTipSharpness: f32,
    pub earWidthRatio: f32,
    pub cheekFlare: f32,
    pub hasDistinctHorn: bool,
    pub earProfile: [f32; 8],
}

impl Default for HeadSilhouetteInfo {
    fn default() -> Self {
        Self {
            valid: false,
            hasWings: false,
            earHeightRatio: 0.22,
            earTipSharpness: 0.55,
            earWidthRatio: 0.28,
            cheekFlare: 0.0,
            hasDistinctHorn: false,
            earProfile: DEFAULT_EAR_PROFILE,
        }
    }
}

/// 匹配 Unity `Mathf.RoundToInt`（四舍六入五成双），保证几何坐标舍入与模组逐像素一致。
pub(crate) fn roundToInt(v: f32) -> i32 {
    v.round_ties_even() as i32
}

pub fn parseSpeciesIndex(species: Option<&str>) -> usize {
    let Some(raw) = species else {
        return 0;
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("milky") || trimmed == "1" {
        1
    } else if trimmed.eq_ignore_ascii_case("dune") || trimmed == "2" {
        2
    } else {
        0
    }
}

/// 从皮肤目录的头部与躯干贴图提取调色板；主毛色仅采样 Head（权重 3）与 Body（权重 2）。
pub fn extractSkinPalette(skinDir: &Path, species: Option<&str>) -> SkinPalette {
    let ct = parseSpeciesIndex(species);
    let pngFiles = collectSkinPngFiles(skinDir);
    let mut pal = SkinPalette {
        hasWings: hasWingInList(&pngFiles),
        ..SkinPalette::default()
    };

    let mut bodyColors: Vec<[u8; 3]> = Vec::with_capacity(512);
    collectTexturePixels(&pngFiles, HEAD_CANDIDATES[ct], &mut bodyColors, 3);
    collectTexturePixels(&pngFiles, BODY_CANDIDATES[ct], &mut bodyColors, 2);

    if bodyColors.len() < 8 {
        return pal;
    }

    pal.hasValidPalette = true;

    let mut tailColors: Vec<[u8; 3]> = Vec::with_capacity(256);
    collectTexturePixels(&pngFiles, TAIL_CANDIDATES[ct], &mut tailColors, 2);

    let mut eyeColors: Vec<[u8; 3]> = Vec::with_capacity(64);
    collectTexturePixels(&pngFiles, EYE_CANDIDATES[ct], &mut eyeColors, 1);

    let furBuckets = buildColorBuckets(&bodyColors);
    let bestChromatic = pickDominantBucket(&furBuckets, 0.22, 0.18, 0.99, -1.0, 0.0, 1.01);
    let bestAny = pickDominantBucket(&furBuckets, 0.0, 0.14, 0.99, -1.0, 0.0, 1.01);
    pal.primaryFur = bestChromatic.or(bestAny).unwrap_or(pal.primaryFur);

    let (pH, pS, pV) = rgbToHsv(pal.primaryFur);

    if let Some(dark) = pickDarkerSameHue(&furBuckets, pH, pS, pV) {
        pal.shadowFur = dark;
    } else {
        let shH = (pH + 0.03) % 1.0;
        pal.shadowFur = hsvToRgb(shH, (pS * 1.12).clamp(0.0, 1.0), (pV * 0.54).clamp(0.10, 0.65));
    }

    if let Some(light) = pickDominantBucket(&furBuckets, 0.0, 0.72, 1.0, -1.0, 0.0, 0.28) {
        pal.secondaryFur = light;
    } else {
        pal.secondaryFur = hsvToRgb(
            pH,
            (pS * 0.28).clamp(0.0, 1.0),
            (pV + 0.18).max(0.80).clamp(0.55, 0.96),
        );
    }

    let mut accentPool = Vec::with_capacity(bodyColors.len() + tailColors.len());
    accentPool.extend_from_slice(&bodyColors);
    accentPool.extend_from_slice(&tailColors);
    let accentBuckets = buildColorBuckets(&accentPool);
    if let Some(distinct) = pickDominantBucket(&accentBuckets, 0.38, 0.30, 1.0, pH, 0.10, 1.01) {
        pal.accentColor = distinct;
    } else {
        pal.accentColor = hsvToRgb(
            (pH + 0.08) % 1.0,
            pS.max(0.45).clamp(0.0, 1.0),
            (pV * 1.05).clamp(0.55, 0.96),
        );
    }

    if !eyeColors.is_empty() {
        let eyeBuckets = buildColorBuckets(&eyeColors);
        if let Some(eyePick) = pickDominantBucket(&eyeBuckets, 0.35, 0.20, 0.98, -1.0, 0.0, 1.01) {
            let (eH, eS, eV) = rgbToHsv(eyePick);
            pal.eyeColor = hsvToRgb(eH, eS.clamp(0.55, 1.0), eV.max(0.65).clamp(0.55, 0.98));
        } else {
            pal.eyeColor = pal.accentColor;
        }
    } else {
        pal.eyeColor = pal.accentColor;
    }

    pal
}

/// 按主毛色 HSV 推导医疗面板 4 色；无有效调色板回退原版绿，主毛偏红时切亮黄危急色防吞没警告。
pub fn suggestPanelColors(palette: &SkinPalette) -> SuggestedPanelColors {
    let primaryFurHex = rgbToHex(palette.primaryFur);
    if !palette.hasValidPalette {
        return SuggestedPanelColors {
            hasValidPalette: false,
            panelColor: "#2D4230".to_string(),
            panelAccentColor: "#2FE081".to_string(),
            panelTextColor: "#18B93B".to_string(),
            panelCritTextColor: "#FF3D5C".to_string(),
            primaryFurHex,
            hasWings: palette.hasWings,
        };
    }

    let (h, s, _v) = rgbToHsv(palette.primaryFur);
    let baseSat = s.clamp(0.12, 0.62);
    let bg = hsvToRgb(h, (baseSat * 0.78).clamp(0.08, 0.52), 0.24);
    let accent = hsvToRgb(h, s.max(0.45).clamp(0.25, 0.85), 0.94);
    let text = hsvToRgb(h, (s * 0.58).clamp(0.12, 0.65), 0.96);
    let critHex = if s > 0.35 && (h < 0.06 || h > 0.92) {
        "#FFDB40"
    } else {
        "#FF3D5C"
    };

    SuggestedPanelColors {
        hasValidPalette: true,
        panelColor: rgbToHex(bg),
        panelAccentColor: rgbToHex(accent),
        panelTextColor: rgbToHex(text),
        panelCritTextColor: critHex.to_string(),
        primaryFurHex,
        hasWings: palette.hasWings,
    }
}

/// 从皮肤目录读取候选头部 PNG 并提取头部轮廓与翅膀存在标志。
pub fn extractHeadFeatures(skinDir: &Path, species: Option<&str>) -> HeadSilhouetteInfo {
    let ct = parseSpeciesIndex(species);
    let pngFiles = collectSkinPngFiles(skinDir);
    let hasWings = hasWingInList(&pngFiles);

    if let Some((w, h, rgba)) = tryLoadFirstCandidate(&pngFiles, HEAD_CANDIDATES[ct]) {
        let mut info = analyzeHeadSilhouette(&rgba, w, h);
        info.hasWings = hasWings;
        return info;
    }

    HeadSilhouetteInfo {
        hasWings,
        ..HeadSilhouetteInfo::default()
    }
}

/// 分析顶部 `y = 0` 的头部 RGBA8 剪影特征（与 Unity 底部 `y = 0` 的 `AnalyzeHeadSilhouette` 逐行对齐）。
pub fn analyzeHeadSilhouette(rgba: &[u8], w: u32, h: u32) -> HeadSilhouetteInfo {
    let mut info = HeadSilhouetteInfo::default();
    let Some(expectedLen) = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4))
    else {
        return info;
    };
    if w < 6 || h < 6 || rgba.len() < expectedLen {
        return info;
    }

    let wi = w as usize;
    let hi = h as usize;
    let mut minX = wi;
    let mut maxX: usize = 0;
    let mut minY = hi;
    let mut maxY: usize = 0;
    let mut any = false;

    for y in 0..hi {
        let row = y * wi;
        for x in 0..wi {
            if rgba[(row + x) * 4 + 3] < 100 {
                continue;
            }
            if !any {
                minX = x;
                maxX = x;
                minY = y;
                maxY = y;
                any = true;
            } else {
                if x < minX {
                    minX = x;
                }
                if x > maxX {
                    maxX = x;
                }
                if y < minY {
                    minY = y;
                }
                if y > maxY {
                    maxY = y;
                }
            }
        }
    }

    if !any || maxX <= minX + 3 || maxY <= minY + 3 {
        return info;
    }

    let bw = maxX - minX + 1;
    let bh = maxY - minY + 1;
    info.valid = true;

    let mut rowWidths = vec![0usize; bh];
    let mut rowSegments = vec![0usize; bh];
    let mut segMaxWidth = vec![0usize; bh];

    // 输入为顶部原点，头顶为 minY，因此 dy=0 直接对应 minY，向下递增到下巴 maxY。
    for dy in 0..bh {
        let y = minY + dy;
        let row = y * wi;
        let mut segs = 0usize;
        let mut curSeg = 0usize;
        let mut bestSeg = 0usize;
        let mut firstX: Option<usize> = None;
        let mut lastX = 0usize;
        for x in minX..=maxX {
            let solid = rgba[(row + x) * 4 + 3] >= 100;
            if solid {
                if firstX.is_none() {
                    firstX = Some(x);
                }
                lastX = x;
                if curSeg == 0 {
                    segs += 1;
                }
                curSeg += 1;
                if curSeg > bestSeg {
                    bestSeg = curSeg;
                }
            } else {
                curSeg = 0;
            }
        }
        rowWidths[dy] = firstX.map(|fx| lastX - fx + 1).unwrap_or(0);
        rowSegments[dy] = segs;
        segMaxWidth[dy] = bestSeg;
    }

    let midStart = bh * 45 / 100;
    let midEnd = (bh - 1).min(bh * 75 / 100);
    let mut midFaceW = 0usize;
    let mut maxMidW = 0usize;
    let mut midCount = 0usize;
    for dy in midStart..=midEnd {
        midFaceW += rowWidths[dy];
        if rowWidths[dy] > maxMidW {
            maxMidW = rowWidths[dy];
        }
        midCount += 1;
    }
    let avgMidW = if midCount > 0 {
        midFaceW as f32 / midCount as f32
    } else {
        bw as f32 * 0.65
    };

    let mut earEndDy = 2usize.max(bh * 28 / 100);
    let mut multiPeakRows = 0usize;
    for dy in 0..(bh * 45 / 100) {
        if rowSegments[dy] >= 2 {
            multiPeakRows += 1;
            earEndDy = earEndDy.max(dy + 1);
        } else if (rowWidths[dy] as f32) < avgMidW * 0.72 {
            earEndDy = earEndDy.max(dy + 1);
        }
    }
    earEndDy = earEndDy.clamp(2, 3usize.max(bh * 44 / 100));
    info.earHeightRatio = (earEndDy as f32 / bh as f32).clamp(0.14, 0.44);
    info.hasDistinctHorn = multiPeakRows >= 2usize.max(bh / 8);

    let baseEarW = (segMaxWidth[earEndDy.min(bh - 1)] as f32).max(1.0);
    let tipEarW = segMaxWidth[(earEndDy / 6).min(bh - 1)] as f32;
    info.earTipSharpness = (tipEarW / baseEarW).clamp(0.12, 0.90);
    info.earWidthRatio = (baseEarW / avgMidW.max(1.0)).clamp(0.18, 0.52);

    let mut profile = [0.0f32; 8];
    for (k, slot) in profile.iter_mut().enumerate() {
        let t = k as f32 / 7.0;
        let dy = roundToInt((1.0 - t) * earEndDy as f32).clamp(0, (bh - 1) as i32) as usize;
        let norm = segMaxWidth[dy] as f32 / baseEarW;
        *slot = norm.clamp(0.12, 1.05);
    }
    for k in 1..8 {
        if profile[k] > profile[k - 1] + 0.08 {
            profile[k] = profile[k - 1];
        }
    }
    info.earProfile = profile;

    let flare = if avgMidW > 1.0 {
        (maxMidW as f32 - avgMidW) / avgMidW
    } else {
        0.0
    };
    info.cheekFlare = flare.clamp(0.0, 0.35);
    info
}

pub fn hasSkinWingTexture(skinDir: &Path) -> bool {
    let pngFiles = collectSkinPngFiles(skinDir);
    hasWingInList(&pngFiles)
}

fn hasWingInList(pngFiles: &[PathBuf]) -> bool {
    pngFiles.iter().any(|p| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .map(|stem| {
                stem.eq_ignore_ascii_case("wingUL") || stem.eq_ignore_ascii_case("wingDL")
            })
            .unwrap_or(false)
    })
}

fn collectSkinPngFiles(skinDir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !skinDir.is_dir() {
        return out;
    }
    collectSkinPngFilesRec(skinDir, skinDir, &mut out);
    out.sort_by(|a, b| {
        a.to_string_lossy()
            .to_ascii_lowercase()
            .cmp(&b.to_string_lossy().to_ascii_lowercase())
    });
    out
}

fn collectSkinPngFilesRec(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if dir == root {
                let name = entry.file_name();
                let nameStr = name.to_string_lossy();
                if nameStr.eq_ignore_ascii_case("Menu")
                    || nameStr.eq_ignore_ascii_case("WoundView")
                {
                    continue;
                }
            }
            collectSkinPngFilesRec(root, &path, out);
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".png") || lower.ends_with(".zones.png") {
            continue;
        }
        out.push(path);
    }
}

fn tryLoadFirstCandidate(
    pngFiles: &[PathBuf],
    candidates: &[&str],
) -> Option<(u32, u32, Vec<u8>)> {
    for &want in candidates {
        for path in pngFiles {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !stem.eq_ignore_ascii_case(want) {
                continue;
            }
            if let Ok(loaded) = imageOps::loadPng(path) {
                return Some(loaded);
            }
        }
    }
    None
}

fn collectTexturePixels(
    pngFiles: &[PathBuf],
    candidates: &[&str],
    dst: &mut Vec<[u8; 3]>,
    weight: usize,
) {
    let Some((w, h, rgba)) = tryLoadFirstCandidate(pngFiles, candidates) else {
        return;
    };
    let wi = w as usize;
    let hi = h as usize;
    let Some(pxCount) = wi.checked_mul(hi) else {
        return;
    };
    if pxCount == 0 || rgba.len() < pxCount * 4 {
        return;
    }

    let step = (pxCount / 1500).max(1);
    let mut i = 0usize;
    while i < pxCount {
        // 按 Unity `GetPixels32()` 的自底向上行序映射步进索引，确保高分图降采样命中相同像素集合。
        let topY = (hi - 1) - (i / wi);
        let x = i % wi;
        let off = (topY * wi + x) * 4;
        if rgba[off + 3] >= 160 {
            let rgb = [rgba[off], rgba[off + 1], rgba[off + 2]];
            for _ in 0..weight {
                dst.push(rgb);
            }
        }
        i += step;
    }
}

#[derive(Default, Clone, Copy)]
struct BucketAcc {
    sumR: u64,
    sumG: u64,
    sumB: u64,
    count: u32,
}

fn buildColorBuckets(colors: &[[u8; 3]]) -> BTreeMap<u16, BucketAcc> {
    let mut map: BTreeMap<u16, BucketAcc> = BTreeMap::new();
    for &[r, g, b] in colors {
        let key = (((r as u16) >> 4) << 8) | (((g as u16) >> 4) << 4) | ((b as u16) >> 4);
        let acc = map.entry(key).or_default();
        acc.sumR += r as u64;
        acc.sumG += g as u64;
        acc.sumB += b as u64;
        acc.count += 1;
    }
    map
}

fn pickDominantBucket(
    buckets: &BTreeMap<u16, BucketAcc>,
    minSat: f32,
    minVal: f32,
    maxVal: f32,
    excludeHue: f32,
    minHueDiff: f32,
    maxSat: f32,
) -> Option<[f32; 3]> {
    let mut bestScore = -1.0f32;
    let mut bestColor = [1.0f32, 1.0, 1.0];

    for acc in buckets.values() {
        if acc.count == 0 {
            continue;
        }
        let denom = acc.count as f32 * 255.0;
        let col = [
            acc.sumR as f32 / denom,
            acc.sumG as f32 / denom,
            acc.sumB as f32 / denom,
        ];
        let (h, s, v) = rgbToHsv(col);
        if s < minSat || s > maxSat || v < minVal || v > maxVal {
            continue;
        }
        if excludeHue >= 0.0 && hueDistance(h, excludeHue) < minHueDiff {
            continue;
        }
        let score = acc.count as f32 * (0.65 + s * 0.7);
        if score > bestScore {
            bestScore = score;
            bestColor = col;
        }
    }

    (bestScore > 0.0).then_some(bestColor)
}

fn pickDarkerSameHue(
    buckets: &BTreeMap<u16, BucketAcc>,
    primaryH: f32,
    primaryS: f32,
    primaryV: f32,
) -> Option<[f32; 3]> {
    let mut bestScore = -1.0f32;
    let mut bestColor = [0.0f32; 3];

    for acc in buckets.values() {
        if acc.count == 0 {
            continue;
        }
        let denom = acc.count as f32 * 255.0;
        let col = [
            acc.sumR as f32 / denom,
            acc.sumG as f32 / denom,
            acc.sumB as f32 / denom,
        ];
        let (h, s, v) = rgbToHsv(col);
        if v < 0.10 || v > primaryV - 0.12 {
            continue;
        }
        if primaryS > 0.20 && (s < 0.20 || hueDistance(h, primaryH) > 0.11) {
            continue;
        }
        let score = acc.count as f32;
        if score > bestScore {
            bestScore = score;
            bestColor = col;
        }
    }

    (bestScore > 0.0).then_some(bestColor)
}

pub(crate) fn hueDistance(h1: f32, h2: f32) -> f32 {
    let d = (h1 - h2).abs();
    if d > 0.5 {
        1.0 - d
    } else {
        d
    }
}

/// 对齐 Unity `Color.RGBToHSV`，返回归一化 `(h, s, v) ∈ [0, 1]`。
pub(crate) fn rgbToHsv([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let v = max;
    let s = if max > 0.0 { delta / max } else { 0.0 };
    let mut h = if delta <= 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta) / 6.0
    } else if max == g {
        (2.0 + (b - r) / delta) / 6.0
    } else {
        (4.0 + (r - g) / delta) / 6.0
    };
    if h < 0.0 {
        h += 1.0;
    }
    (h, s, v)
}

/// 对齐 Unity `Color.HSVToRGB`。
pub(crate) fn hsvToRgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let v = v.clamp(0.0, 1.0);
    let s = s.clamp(0.0, 1.0);
    if s <= 0.0 {
        return [v, v, v];
    }
    if v <= 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let hf = h.rem_euclid(1.0) * 6.0;
    let sector = hf.floor() as i32;
    let f = hf - sector as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match sector.rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

pub(crate) fn rgbToHex([r, g, b]: [f32; 3]) -> String {
    let toByte = |c: f32| roundToInt(c.clamp(0.0, 1.0) * 255.0).clamp(0, 255) as u8;
    format!("#{:02X}{:02X}{:02X}", toByte(r), toByte(g), toByte(b))
}
