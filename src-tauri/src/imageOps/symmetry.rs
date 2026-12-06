// 统一双倍整数坐标（axis2）对称绘画数学模型与对称像素操作。

use serde::{Deserialize, Serialize};

use crate::historyManager::PixelDiff;

use super::{
    applyFill, applyGradient, blendStraightSourceOver, copyRect, emptyDiff,
    evalLinearGradientAlpha, rgbaByteLen,
};

/// 对称轴模式：`x` 为竖轴（左右镜像），`y` 为横轴（上下镜像），`xy` 为四向十字镜像。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SymmetryMode {
    #[default]
    None,
    X,
    Y,
    Xy,
}

impl SymmetryMode {
    pub fn hasX(self) -> bool {
        matches!(self, Self::X | Self::Xy)
    }

    pub fn hasY(self) -> bool {
        matches!(self, Self::Y | Self::Xy)
    }

    pub fn isActive(self) -> bool {
        self != Self::None
    }
}

/// 对称轴参数：`axisX2`/`axisY2` 为像素边缘坐标 × 2（`None` 时默认居中 `dim`），
/// 借整数倍统一偶数宽像素缝隙（如 `46 -> 23.0`）与奇数宽像元中心（如 `45 -> 22.5`）并消除浮点误差。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SymmetrySpec {
    #[serde(default)]
    pub mode: SymmetryMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axisX2: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axisY2: Option<i32>,
}

impl SymmetrySpec {
    pub fn isActive(self) -> bool {
        self.mode.isActive()
    }
}

fn resolveAxis2I64(opt: Option<i32>, dim: u32) -> i64 {
    let maxAxis = (dim as i64) * 2;
    match opt {
        Some(v) => (v as i64).clamp(0, maxAxis),
        None => dim as i64,
    }
}

/// 将可选双倍轴坐标解析并安全钳位到 `[0, 2 * dim]`（`i32` 上限保护防极端尺寸溢出）。
pub fn resolveAxis2(opt: Option<i32>, dim: u32) -> i32 {
    resolveAxis2I64(opt, dim).min(i32::MAX as i64) as i32
}

/// 单像素中心关于 `axis2` 的镜像坐标：`mx = axis2 - 1 - c`（`i64` 中间运算防溢出）。
pub fn mirrorCoord(c: i32, axis2: i32) -> i32 {
    ((axis2 as i64) - 1 - (c as i64)).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

fn expandAxisCoords(coord: i32, dim: u32, optAxis: Option<i32>, enabled: bool) -> Vec<i64> {
    let base = coord as i64;
    let mut out = Vec::with_capacity(2);
    out.push(base);
    if enabled {
        let axis2 = resolveAxis2I64(optAxis, dim);
        let mirrored = axis2 - 1 - base;
        if mirrored != base {
            out.push(mirrored);
        }
    }
    out
}

/// 展开去重且裁剪到 `[0, width) × [0, height)` 内的镜像像素坐标，主点始终排在首位。
pub fn expandPoints(
    cx: i32,
    cy: i32,
    width: u32,
    height: u32,
    spec: Option<SymmetrySpec>,
) -> Vec<(i32, i32)> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let s = spec.unwrap_or_default();
    let xs = expandAxisCoords(cx, width, s.axisX2, s.mode.hasX());
    let ys = expandAxisCoords(cy, height, s.axisY2, s.mode.hasY());
    let w = width as i64;
    let h = height as i64;
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for &y in &ys {
        if y < 0 || y >= h {
            continue;
        }
        for &x in &xs {
            if x < 0 || x >= w {
                continue;
            }
            out.push((x as i32, y as i32));
        }
    }
    out
}

/// 展开去重但不裁剪到画布内的镜像笔刷中心点，保留柔边大笔刷在画布外沿擦边落笔的对称性。
pub fn expandStampCenters(
    cx: i32,
    cy: i32,
    width: u32,
    height: u32,
    spec: Option<SymmetrySpec>,
) -> Vec<(i32, i32)> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let s = spec.unwrap_or_default();
    let xs = expandAxisCoords(cx, width, s.axisX2, s.mode.hasX());
    let ys = expandAxisCoords(cy, height, s.axisY2, s.mode.hasY());
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for &y in &ys {
        let Ok(yi) = i32::try_from(y) else { continue };
        for &x in &xs {
            let Ok(xi) = i32::try_from(x) else { continue };
            out.push((xi, yi));
        }
    }
    out
}

fn expandAxisRange(
    center: i32,
    size: i64,
    dim: u32,
    optAxis: Option<i32>,
    enabled: bool,
) -> Vec<(i64, i64)> {
    let half = size / 2;
    let r0 = (center as i64) - half;
    let r1 = r0 + size;
    let mut ranges = Vec::with_capacity(2);
    ranges.push((r0, r1));
    if enabled {
        let axis2 = resolveAxis2I64(optAxis, dim);
        // 先镜像未裁剪半开区间，避免偶数笔刷 1px 偏移及贴边先裁剪造成的偏心轴失真。
        let m = (axis2 - r1, axis2 - r0);
        if m != (r0, r1) {
            ranges.push(m);
        }
    }
    ranges
}

/// 展开矩形笔刷的对称半开区间：先镜像未裁剪 `[x0, x1)`/`[y0, y1)`，去重后再各自独立裁剪到画布。
pub fn expandBrushRects(
    width: u32,
    height: u32,
    cx: i32,
    cy: i32,
    size: u8,
    spec: Option<SymmetrySpec>,
) -> Vec<(u32, u32, u32, u32)> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let s = size.clamp(1, 32) as i64;
    let sym = spec.unwrap_or_default();
    let xRanges = expandAxisRange(cx, s, width, sym.axisX2, sym.mode.hasX());
    let yRanges = expandAxisRange(cy, s, height, sym.axisY2, sym.mode.hasY());
    let w = width as i64;
    let h = height as i64;
    let mut out: Vec<(u32, u32, u32, u32)> = Vec::with_capacity(xRanges.len() * yRanges.len());
    for &(ry0, ry1) in &yRanges {
        let cy0 = ry0.max(0).min(h);
        let cy1 = ry1.max(0).min(h);
        if cy0 >= cy1 {
            continue;
        }
        for &(rx0, rx1) in &xRanges {
            let cx0 = rx0.max(0).min(w);
            let cx1 = rx1.max(0).min(w);
            if cx0 >= cx1 {
                continue;
            }
            let rect = (cx0 as u32, cy0 as u32, cx1 as u32, cy1 as u32);
            if !out.contains(&rect) {
                out.push(rect);
            }
        }
    }
    out
}

fn foldAxis1D(coord: u32, a0: i32, a1: i32, axis2: i64) -> i64 {
    // 像素中心 `c + 0.5` 同乘 2 为 `2*c + 1`，与 `axis2` 纯整数比较消除 0.5 边界浮点误差。
    let a0Twice = (a0 as i64) * 2 + 1;
    let anchor2 = if a0Twice == axis2 {
        (a1 as i64) * 2 + 1
    } else {
        a0Twice
    };
    let anchorLow = anchor2 <= axis2;
    let p2 = (coord as i64) * 2 + 1;
    if (p2 <= axis2) == anchorLow {
        coord as i64
    } else {
        axis2 - 1 - (coord as i64)
    }
}

/// 将渐变目标像素 `(x, y)` 折叠回起点 `(x0, y0)` 所在半平面/象限，单次采样混合不叠深。
/// 返回坐标在偏心轴下可能落在画布外，供线性渐变公式直接投影而不应提前裁剪。
pub fn foldGradientCoord(
    x: u32,
    y: u32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    width: u32,
    height: u32,
    spec: Option<SymmetrySpec>,
) -> (i32, i32) {
    let sym = spec.unwrap_or_default();
    let sx = if sym.mode.hasX() {
        foldAxis1D(x, x0, x1, resolveAxis2I64(sym.axisX2, width))
    } else {
        x as i64
    };
    let sy = if sym.mode.hasY() {
        foldAxis1D(y, y0, y1, resolveAxis2I64(sym.axisY2, height))
    } else {
        y as i64
    };
    (
        sx.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        sy.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
    )
}

fn unionRects(rects: &[(u32, u32, u32, u32)]) -> Option<(u32, u32, u32, u32)> {
    let mut iter = rects.iter().copied();
    let first = iter.next()?;
    Some(iter.fold(first, |acc, r| {
        (acc.0.min(r.0), acc.1.min(r.1), acc.2.max(r.2), acc.3.max(r.3))
    }))
}

pub fn applyBrushWithSymmetry(
    pixels: &mut Vec<u8>,
    width: u32,
    height: u32,
    cx: i32,
    cy: i32,
    brushSize: u8,
    color: [u8; 4],
    spec: Option<SymmetrySpec>,
) -> PixelDiff {
    let Some(expected) = rgbaByteLen(width, height) else {
        return emptyDiff();
    };
    if pixels.len() < expected {
        return emptyDiff();
    }
    let rects = expandBrushRects(width, height, cx, cy, brushSize, spec);
    let Some((ux0, uy0, ux1, uy1)) = unionRects(&rects) else {
        return emptyDiff();
    };
    let before = copyRect(pixels, width, ux0, uy0, ux1, uy1);
    for (x0, y0, x1, y1) in rects {
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
                pixels[idx..idx + 4].copy_from_slice(&color);
            }
        }
    }
    let after = copyRect(pixels, width, ux0, uy0, ux1, uy1);
    PixelDiff::new(ux0, uy0, ux1 - ux0, uy1 - uy0, before, after)
}

pub fn applyEraserWithSymmetry(
    pixels: &mut Vec<u8>,
    width: u32,
    height: u32,
    cx: i32,
    cy: i32,
    brushSize: u8,
    spec: Option<SymmetrySpec>,
) -> PixelDiff {
    let Some(expected) = rgbaByteLen(width, height) else {
        return emptyDiff();
    };
    if pixels.len() < expected {
        return emptyDiff();
    }
    let rects = expandBrushRects(width, height, cx, cy, brushSize, spec);
    let Some((ux0, uy0, ux1, uy1)) = unionRects(&rects) else {
        return emptyDiff();
    };
    let before = copyRect(pixels, width, ux0, uy0, ux1, uy1);
    for (x0, y0, x1, y1) in rects {
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = ((y as usize) * (width as usize) + (x as usize)) * 4 + 3;
                pixels[idx] = 0;
            }
        }
    }
    let after = copyRect(pixels, width, ux0, uy0, ux1, uy1);
    PixelDiff::new(ux0, uy0, ux1 - ux0, uy1 - uy0, before, after)
}

/// 基于只读 `before` 缓冲计算单种子 4 连通可达像元并并入 `unionMask`，确保多种子顺序无关。
fn collectFloodMask(
    pixels: &[u8],
    width: usize,
    height: usize,
    sx: usize,
    sy: usize,
    color: [u8; 4],
    tolerance: u8,
    unionMask: &mut [bool],
) -> Option<(u32, u32, u32, u32)> {
    let startPi = sy * width + sx;
    let startOff = startPi * 4;
    let target = [
        pixels[startOff],
        pixels[startOff + 1],
        pixels[startOff + 2],
        pixels[startOff + 3],
    ];
    if target == color || (target[3] == 0 && color[3] == 0) {
        return None;
    }
    let tol = tolerance as i32;
    let matches = |off: usize| -> bool {
        if target[3] == 0 && pixels[off + 3] == 0 {
            return true;
        }
        (pixels[off] as i32 - target[0] as i32).abs() <= tol
            && (pixels[off + 1] as i32 - target[1] as i32).abs() <= tol
            && (pixels[off + 2] as i32 - target[2] as i32).abs() <= tol
            && (pixels[off + 3] as i32 - target[3] as i32).abs() <= tol
    };
    let mut visited = vec![false; width * height];
    visited[startPi] = true;
    let mut stack = vec![(sx, sy)];
    let (mut minX, mut minY, mut maxX, mut maxY) = (width, height, 0usize, 0usize);
    let mut any = false;
    while let Some((x, y)) = stack.pop() {
        let pi = y * width + x;
        if !matches(pi * 4) {
            continue;
        }
        unionMask[pi] = true;
        any = true;
        minX = minX.min(x);
        maxX = maxX.max(x);
        minY = minY.min(y);
        maxY = maxY.max(y);
        let neighbors = [
            x.checked_sub(1).map(|nx| (nx, y)),
            (x + 1 < width).then_some((x + 1, y)),
            y.checked_sub(1).map(|ny| (x, ny)),
            (y + 1 < height).then_some((x, y + 1)),
        ];
        for nb in neighbors.into_iter().flatten() {
            let ni = nb.1 * width + nb.0;
            if !visited[ni] {
                visited[ni] = true;
                stack.push(nb);
            }
        }
    }
    any.then_some((minX as u32, minY as u32, maxX as u32 + 1, maxY as u32 + 1))
}

/// 基于同一份填充前缓冲求所有镜像种子可达像元并集，再一次性写入并生成单个 union `PixelDiff`（严格顺序无关）。
pub fn applyFillWithSymmetry(
    pixels: &mut Vec<u8>,
    width: u32,
    height: u32,
    cx: i32,
    cy: i32,
    color: [u8; 4],
    tolerance: u8,
    spec: Option<SymmetrySpec>,
) -> PixelDiff {
    let Some(expected) = rgbaByteLen(width, height) else {
        return emptyDiff();
    };
    if width == 0 || height == 0 || pixels.len() < expected {
        return emptyDiff();
    }
    let seeds = expandPoints(cx, cy, width, height, spec);
    if seeds.is_empty() {
        return emptyDiff();
    }
    if seeds.len() == 1 {
        let (sx, sy) = seeds[0];
        return applyFill(pixels, width, height, sx, sy, color, tolerance);
    }
    let w = width as usize;
    let h = height as usize;
    let mut unionMask = vec![false; w * h];
    let mut union: Option<(u32, u32, u32, u32)> = None;
    for (sx, sy) in seeds {
        let Some(r) = collectFloodMask(
            pixels,
            w,
            h,
            sx as usize,
            sy as usize,
            color,
            tolerance,
            &mut unionMask,
        ) else {
            continue;
        };
        union = Some(match union {
            Some(acc) => (acc.0.min(r.0), acc.1.min(r.1), acc.2.max(r.2), acc.3.max(r.3)),
            None => r,
        });
    }
    let Some((ux0, uy0, ux1, uy1)) = union else {
        return emptyDiff();
    };
    let before = copyRect(pixels, width, ux0, uy0, ux1, uy1);
    for y in uy0..uy1 {
        for x in ux0..ux1 {
            let pi = (y as usize) * w + (x as usize);
            if unionMask[pi] {
                let off = pi * 4;
                pixels[off..off + 4].copy_from_slice(&color);
            }
        }
    }
    let after = copyRect(pixels, width, ux0, uy0, ux1, uy1);
    PixelDiff::new(ux0, uy0, ux1 - ux0, uy1 - uy0, before, after)
}

/// 基于半平面/象限折叠采样绘制对称线性渐变：每个像素仅做一次 straight-alpha source-over 混合。
pub fn applyGradientWithSymmetry(
    pixels: &mut Vec<u8>,
    width: u32,
    height: u32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: [u8; 4],
    spec: Option<SymmetrySpec>,
) -> PixelDiff {
    if !spec.is_some_and(SymmetrySpec::isActive) {
        return applyGradient(pixels, width, height, x0, y0, x1, y1, color);
    }
    let Some(expected) = rgbaByteLen(width, height) else {
        return emptyDiff();
    };
    if width == 0 || height == 0 || pixels.len() < expected {
        return emptyDiff();
    }
    let dx = (x1 as i64 - x0 as i64) as f32;
    let dy = (y1 as i64 - y0 as i64) as f32;
    let lenSq = dx * dx + dy * dy;
    let useFallback = lenSq < 1e-3;
    let before = copyRect(pixels, width, 0, 0, width, height);
    let baseAlpha = color[3] as f32;
    for y in 0..height {
        for x in 0..width {
            let (sx, sy) = foldGradientCoord(x, y, x0, y0, x1, y1, width, height, spec);
            let srcA = evalLinearGradientAlpha(
                sx as i64,
                sy as i64,
                x0 as i64,
                y0 as i64,
                dx,
                dy,
                lenSq,
                useFallback,
                baseAlpha,
            );
            if srcA == 0 {
                continue;
            }
            let base = ((y as usize) * (width as usize) + (x as usize)) * 4;
            blendStraightSourceOver(&mut pixels[base..base + 4], color, srcA);
        }
    }
    let after = copyRect(pixels, width, 0, 0, width, height);
    PixelDiff::new(0, 0, width, height, before, after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::historyManager;
    use crate::imageOps::{compositeSoftStroke, stampSoftCoverage};

    fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    fn setPx(buf: &mut [u8], w: u32, x: u32, y: u32, color: [u8; 4]) {
        let i = ((y * w + x) * 4) as usize;
        buf[i..i + 4].copy_from_slice(&color);
    }

    #[test]
    fn serdeRoundTripAndDefaults() {
        let spec: SymmetrySpec = serde_json::from_str("{}").unwrap();
        assert_eq!(spec.mode, SymmetryMode::None);
        assert_eq!(spec.axisX2, None);
        assert_eq!(spec.axisY2, None);

        for (mode, wire) in [
            (SymmetryMode::None, "\"none\""),
            (SymmetryMode::X, "\"x\""),
            (SymmetryMode::Y, "\"y\""),
            (SymmetryMode::Xy, "\"xy\""),
        ] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), wire);
            assert_eq!(serde_json::from_str::<SymmetryMode>(wire).unwrap(), mode);
        }
    }

    #[test]
    fn resolveAxisAndMirrorPreventOverflow() {
        assert_eq!(resolveAxis2(None, 46), 46);
        assert_eq!(resolveAxis2(None, 45), 45);
        assert_eq!(resolveAxis2(Some(-999), 10), 0);
        assert_eq!(resolveAxis2(Some(999), 10), 20);
        assert_eq!(resolveAxis2(Some(i32::MIN), 10), 0);
        assert_eq!(resolveAxis2(Some(i32::MAX), 10), 20);
        assert_eq!(resolveAxis2(Some(i32::MAX), u32::MAX), i32::MAX);

        assert_eq!(mirrorCoord(0, 46), 45);
        assert_eq!(mirrorCoord(22, 46), 23);
        assert_eq!(mirrorCoord(22, 45), 22);
        let _ = mirrorCoord(i32::MIN, i32::MAX);
        let _ = mirrorCoord(i32::MAX, i32::MIN);
        assert!(expandPoints(i32::MIN, i32::MAX, 16, 16, Some(SymmetrySpec {
            mode: SymmetryMode::Xy,
            axisX2: Some(i32::MAX),
            axisY2: Some(i32::MIN),
        }))
        .is_empty());
        assert!(expandBrushRects(16, 16, i32::MIN, i32::MAX, 4, Some(SymmetrySpec {
            mode: SymmetryMode::Xy,
            axisX2: Some(i32::MAX),
            axisY2: Some(i32::MIN),
        }))
        .is_empty());
    }

    #[test]
    fn expandPointsDeduplicatesCenterPixelOnOddCanvas() {
        let spec = Some(SymmetrySpec {
            mode: SymmetryMode::Xy,
            axisX2: None,
            axisY2: None,
        });
        assert_eq!(expandPoints(4, 4, 9, 9, spec), vec![(4, 4)]);
        assert_eq!(expandPoints(4, 1, 9, 9, spec), vec![(4, 1), (4, 7)]);
        assert_eq!(
            expandPoints(1, 2, 10, 8, spec),
            vec![(1, 2), (8, 2), (1, 5), (8, 5)]
        );
    }

    #[test]
    fn expandBrushRectsEvenAndOddSizesAndEdgeUnclippedMirror() {
        let xSym = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });
        // 偶数宽 10 + 偶数笔刷 2：主区间 [1,3)，镜像 [7,9)，无 1px 偏移。
        assert_eq!(
            expandBrushRects(10, 6, 2, 2, 2, xSym),
            vec![(1, 1, 3, 3), (7, 1, 9, 3)]
        );
        // 奇数宽 9 + 奇数笔刷 3 落在轴心：去重为单个矩形。
        assert_eq!(
            expandBrushRects(9, 5, 4, 2, 3, xSym),
            vec![(3, 1, 6, 4)]
        );
        // 偏心轴 axisX2=8 + 贴边 cx=0, size=4：主未裁剪 [-2,2) -> 镜像 [6,10) 完整保留画布内 4 列。
        let offAxis = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: Some(8),
            axisY2: None,
        });
        assert_eq!(
            expandBrushRects(10, 4, 0, 2, 4, offAxis),
            vec![(0, 0, 2, 4), (6, 0, 10, 4)]
        );
    }

    #[test]
    fn brushAndEraserSymmetryAndSingleDiffUndo() {
        let w = 10;
        let h = 6;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let spec = Some(SymmetrySpec {
            mode: SymmetryMode::Xy,
            axisX2: None,
            axisY2: None,
        });
        let color = [200, 100, 50, 255];
        let diff = applyBrushWithSymmetry(&mut pixels, w, h, 2, 1, 2, color, spec);
        // x: [1,3) 和 [7,9), y: [0,2) 和 [4,6)
        for &(x, y) in &[(1, 0), (2, 1), (7, 0), (8, 1), (1, 4), (8, 5)] {
            assert_eq!(px(&pixels, w, x, y), color);
        }
        assert_eq!(px(&pixels, w, 5, 3), [0, 0, 0, 0]);
        assert_eq!((diff.x, diff.y, diff.width, diff.height), (1, 0, 8, 6));

        // 橡皮仅清 alpha 保留 RGB
        let eraseDiff = applyEraserWithSymmetry(&mut pixels, w, h, 2, 1, 2, spec);
        assert_eq!(px(&pixels, w, 1, 0), [200, 100, 50, 0]);
        assert_eq!(px(&pixels, w, 8, 5), [200, 100, 50, 0]);
        historyManager::applyBefore(&mut pixels, w, &eraseDiff);
        assert_eq!(px(&pixels, w, 8, 5), color);
        historyManager::applyBefore(&mut pixels, w, &diff);
        assert!(pixels.iter().all(|&b| b == 0));
    }

    #[test]
    fn softBrushCrossAxisUsesMaxCoverageWithoutDoubleDarkening() {
        let w = 12;
        let h = 12;
        let baseline = vec![0u8; (w * h * 4) as usize];
        let color = [255, 0, 0, 128];
        let spec = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });
        let mut covSym = vec![0u8; (w * h) as usize];
        for (sx, sy) in expandStampCenters(5, 5, w, h, spec) {
            stampSoftCoverage(&mut covSym, w, h, sx, sy, 6, 128);
        }
        let mut covLeft = vec![0u8; (w * h) as usize];
        stampSoftCoverage(&mut covLeft, w, h, 5, 5, 6, 128);
        let mut covRight = vec![0u8; (w * h) as usize];
        stampSoftCoverage(&mut covRight, w, h, 6, 5, 6, 128);
        for i in 0..covSym.len() {
            assert_eq!(covSym[i], covLeft[i].max(covRight[i]));
        }
        let mut out = baseline.clone();
        compositeSoftStroke(&mut out, &baseline, &covSym, w, (0, 0, w, h), color);
        // 对称轴两侧像素严格一致且不超过单次 color[3]=128 上限。
        assert_eq!(px(&out, w, 5, 5), px(&out, w, 6, 5));
        assert!(px(&out, w, 5, 5)[3] <= 128);
    }

    #[test]
    fn fillSymmetrySeparateAndConnectedRegionsSingleDiff() {
        let w = 10;
        let h = 5;
        let wall = [0, 0, 0, 255];
        let red = [255, 0, 0, 255];
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        // 中间双列墙隔开左右两个独立透明区域。
        for y in 0..h {
            setPx(&mut pixels, w, 4, y, wall);
            setPx(&mut pixels, w, 5, y, wall);
        }
        let orig = pixels.clone();
        let spec = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });
        let diff = applyFillWithSymmetry(&mut pixels, w, h, 1, 2, red, 0, spec);
        assert_eq!(px(&pixels, w, 0, 0), red);
        assert_eq!(px(&pixels, w, 9, 4), red);
        assert_eq!(px(&pixels, w, 4, 2), wall);
        assert_eq!((diff.x, diff.y, diff.width, diff.height), (0, 0, 10, 5));
        historyManager::applyBefore(&mut pixels, w, &diff);
        assert_eq!(pixels, orig);

        // 跨轴连通区域：二次种子命中已填颜色不应出错。
        let mut open = vec![0u8; (w * h * 4) as usize];
        let openDiff = applyFillWithSymmetry(&mut open, w, h, 1, 2, red, 0, spec);
        assert_eq!(px(&open, w, 8, 2), red);
        historyManager::applyBefore(&mut open, w, &openDiff);
        assert!(open.iter().all(|&b| b == 0));
    }

    #[test]
    fn gradientSymmetryEvenOddAxisOnCenterXyAndOffAxis() {
        let color = [200, 50, 20, 200];
        // 1) 奇数宽 9，起点就在轴心 x0=4 向右拖到 x1=8：两侧完全镜像对称。
        let w = 9;
        let h = 5;
        let mut oddBuf = vec![0u8; (w * h * 4) as usize];
        let xSpec = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });
        applyGradientWithSymmetry(&mut oddBuf, w, h, 4, 2, 8, 2, color, xSpec);
        for x in 0..4 {
            assert_eq!(px(&oddBuf, w, x, 2), px(&oddBuf, w, 8 - x, 2));
        }
        assert_eq!(px(&oddBuf, w, 4, 2)[3], 200);
        assert_eq!(px(&oddBuf, w, 0, 2)[3], 0);
        assert_eq!(px(&oddBuf, w, 8, 2)[3], 0);

        // 2) XY 四向对称（偶数 10×8）
        let (ew, eh) = (10, 8);
        let mut xyBuf = vec![10, 20, 30, 120].repeat((ew * eh) as usize);
        let before = xyBuf.clone();
        let xySpec = Some(SymmetrySpec {
            mode: SymmetryMode::Xy,
            axisX2: None,
            axisY2: None,
        });
        let diff = applyGradientWithSymmetry(&mut xyBuf, ew, eh, 1, 1, 4, 3, color, xySpec);
        for y in 0..eh {
            for x in 0..ew {
                let p = px(&xyBuf, ew, x, y);
                assert_eq!(p, px(&xyBuf, ew, ew - 1 - x, y));
                assert_eq!(p, px(&xyBuf, ew, x, eh - 1 - y));
                assert_eq!(p, px(&xyBuf, ew, ew - 1 - x, eh - 1 - y));
            }
        }
        // 单次混合：锚点 (1,1) 与无对称单次混合严格相同，不叠深。
        let mut plain = before.clone();
        applyGradient(&mut plain, ew, eh, 1, 1, 4, 3, color);
        assert_eq!(px(&xyBuf, ew, 1, 1), px(&plain, ew, 1, 1));
        historyManager::applyBefore(&mut xyBuf, ew, &diff);
        assert_eq!(xyBuf, before);

        // 3) 偏心轴 axisX2=6（轴在 3.0）：x=2 与 x=3、x=1 与 x=4、x=0 与 x=5 对称，远侧 x=8 折叠到 -3 不 panic。
        let mut offBuf = vec![0u8; (10 * 2 * 4) as usize];
        let offSpec = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: Some(6),
            axisY2: None,
        });
        applyGradientWithSymmetry(&mut offBuf, 10, 2, 2, 0, 0, 0, color, offSpec);
        assert_eq!(px(&offBuf, 10, 2, 0), px(&offBuf, 10, 3, 0));
        assert_eq!(px(&offBuf, 10, 1, 0), px(&offBuf, 10, 4, 0));
        assert_eq!(px(&offBuf, 10, 0, 0), px(&offBuf, 10, 5, 0));
        assert_eq!(px(&offBuf, 10, 8, 0)[3], 0);
    }

    #[test]
    fn fillSymmetryWithToleranceIsOrderIndependent() {
        let base = vec![
            0, 0, 0, 255, // x=0
            0, 0, 0, 255, // x=1
            10, 0, 0, 255, // x=2
            20, 0, 0, 255, // x=3
        ];
        let xSym = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });
        let fill = [255, 0, 0, 255];
        let mut fromLeft = base.clone();
        let diffL = applyFillWithSymmetry(&mut fromLeft, 4, 1, 1, 0, fill, 10, xSym);
        let mut fromRight = base.clone();
        let diffR = applyFillWithSymmetry(&mut fromRight, 4, 1, 2, 0, fill, 10, xSym);
        assert_eq!(fromLeft, fromRight);
        assert_eq!(fromLeft, fill.repeat(4));
        historyManager::applyBefore(&mut fromLeft, 4, &diffL);
        historyManager::applyBefore(&mut fromRight, 4, &diffR);
        assert_eq!(fromLeft, base);
        assert_eq!(fromRight, base);
    }
}
