// 主菜单 3 帧眨眼立绘、逻辑网格白色描边与选角角色+白框生成（1:1 对齐 SkinSync `SkinAutoArtGenerator`）。

use std::path::Path;

use crate::apiLayer::ApiError;
use crate::imageOps;

use super::fkAssembler::{self, AssembledBuffer, FkPoseKind};
use super::palette::{self, roundToInt};

const BASE_MENU_W: u32 = 960;
const BASE_MENU_H: u32 = 540;

#[derive(Debug, Clone)]
pub struct GeneratedMenuPortraitSet {
    pub width: u32,
    pub height: u32,
    pub portrait: Vec<u8>,
    pub portraitBlink1: Vec<u8>,
    pub portraitBlink2: Vec<u8>,
    pub outline: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct GeneratedSelectCardPair {
    pub width: u32,
    pub height: u32,
    pub selectRgba: Vec<u8>,
    pub selectFrameRgba: Vec<u8>,
}

/// 生成主菜单 3 帧眨眼立绘与逻辑网格 4 邻域 1 格纯白描边（默认 `960×540`，`hiRes2x` 为 `1920×1080`）。
pub fn generateMenuPortraitSet(
    skinDir: &Path,
    species: Option<&str>,
    hiRes2x: bool,
) -> Result<Option<GeneratedMenuPortraitSet>, ApiError> {
    let ct = palette::parseSpeciesIndex(species);
    let pose = match ct {
        1 => FkPoseKind::MenuMilky,
        2 => FkPoseKind::MenuDune,
        _ => FkPoseKind::MenuExperiment,
    };
    let openEye = match ct {
        1 => "EyeHalfClosed",
        2 => "EyePanic",
        _ => "EyeOpen",
    };

    let f0 = fkAssembler::assembleCharacter(skinDir, ct, pose, openEye);
    if !f0.hasPixels {
        return Ok(None);
    }

    let f1Raw = fkAssembler::assembleCharacter(skinDir, ct, pose, "EyeHalfClosed");
    let f1 = if f1Raw.hasPixels { f1Raw } else { f0.clone() };
    let f2Raw = fkAssembler::assembleCharacter(skinDir, ct, pose, "EyeClosed");
    let f2 = if f2Raw.hasPixels { f2Raw } else { f1.clone() };

    let minX = f0.minX.min(f1.minX).min(f2.minX);
    let minY = f0.minY.min(f1.minY).min(f2.minY);
    let maxX = f0.maxX.max(f1.maxX).max(f2.maxX);
    let maxY = f0.maxY.max(f1.maxY).max(f2.maxY);
    let cropW = maxX - minX + 1;
    let cropH = maxY - minY + 1;
    if cropW < 4 || cropH < 4 {
        return Ok(None);
    }

    let scaleByH = (255.0 / cropH as f32).floor() as i32;
    let scaleByW = (380.0 / cropW as f32).floor() as i32;
    let intScale = scaleByH.min(scaleByW).clamp(2, 5);

    let drawW = cropW as i32 * intScale;
    let drawH = cropH as i32 * intScale;
    let canvasW = BASE_MENU_W as i32;
    let canvasH = BASE_MENU_H as i32;
    let dstLeft = (256 - drawW / 2).clamp(20, canvasW - drawW - 20);
    let dstBottom = 86i32.clamp(16, canvasH - drawH - 16);

    let mut portrait = buildMenuFrame(
        &f0, minX, minY, cropW, cropH, intScale, canvasW, canvasH, dstLeft, dstBottom,
    );
    let mut portraitBlink1 = buildMenuFrame(
        &f1, minX, minY, cropW, cropH, intScale, canvasW, canvasH, dstLeft, dstBottom,
    );
    let mut portraitBlink2 = buildMenuFrame(
        &f2, minX, minY, cropW, cropH, intScale, canvasW, canvasH, dstLeft, dstBottom,
    );
    let mut outline = buildMenuOutline(
        &f0, minX, minY, cropW, cropH, intScale, canvasW, canvasH, dstLeft, dstBottom,
    );

    let (outW, outH) = if hiRes2x {
        let w2 = BASE_MENU_W * 2;
        let h2 = BASE_MENU_H * 2;
        portrait = imageOps::scaleNearest(&portrait, BASE_MENU_W, BASE_MENU_H, w2, h2);
        portraitBlink1 = imageOps::scaleNearest(&portraitBlink1, BASE_MENU_W, BASE_MENU_H, w2, h2);
        portraitBlink2 = imageOps::scaleNearest(&portraitBlink2, BASE_MENU_W, BASE_MENU_H, w2, h2);
        outline = imageOps::scaleNearest(&outline, BASE_MENU_W, BASE_MENU_H, w2, h2);
        (w2, h2)
    } else {
        (BASE_MENU_W, BASE_MENU_H)
    };

    Ok(Some(GeneratedMenuPortraitSet {
        width: outW,
        height: outH,
        portrait,
        portraitBlink1,
        portraitBlink2,
        outline,
    }))
}

/// 生成选角界面 3× 网格角色图及 8 邻域 1px 实心纯白选中轮廓（`cropW*3+6 × cropH*3+6`）。
pub fn generateSelectCardPair(
    skinDir: &Path,
    species: Option<&str>,
) -> Result<Option<GeneratedSelectCardPair>, ApiError> {
    let ct = palette::parseSpeciesIndex(species);
    let pose = match ct {
        1 => FkPoseKind::SelectMilky,
        2 => FkPoseKind::SelectDune,
        _ => FkPoseKind::SelectExperiment,
    };
    let eye = if ct == 1 { "EyeHappy" } else { "EyeOpen" };

    let buf = fkAssembler::assembleCharacter(skinDir, ct, pose, eye);
    if !buf.hasPixels {
        return Ok(None);
    }

    let cropW = (buf.maxX - buf.minX + 1) as usize;
    let cropH = (buf.maxY - buf.minY + 1) as usize;
    if cropW < 4 || cropH < 4 {
        return Ok(None);
    }

    const GRID_SCALE: usize = 3;
    const PAD: usize = 3;
    let outW = cropW * GRID_SCALE + PAD * 2;
    let outH = cropH * GRID_SCALE + PAD * 2;

    let mut innerPx = vec![0u8; outW * outH * 4];
    let mut solid = vec![false; outW * outH];
    let bufW = buf.width as usize;
    let minX = buf.minX as usize;
    let minY = buf.minY as usize;

    for y in 0..cropH {
        let srcRow = (minY + y) * bufW;
        let baseDstY = PAD + y * GRID_SCALE;
        for x in 0..cropW {
            let s = (srcRow + minX + x) * 4;
            let a = buf.rgba[s + 3];
            if a < 12 {
                continue;
            }
            let col = [buf.rgba[s], buf.rgba[s + 1], buf.rgba[s + 2], a];
            let isSolid = a >= 96;
            let baseDstX = PAD + x * GRID_SCALE;
            for dy in 0..GRID_SCALE {
                let py = baseDstY + dy;
                let dstRow = py * outW;
                for dx in 0..GRID_SCALE {
                    let pxX = baseDstX + dx;
                    let off = (dstRow + pxX) * 4;
                    innerPx[off..off + 4].copy_from_slice(&col);
                    if isSolid {
                        solid[dstRow + pxX] = true;
                    }
                }
            }
        }
    }

    let mut framePx = vec![0u8; outW * outH * 4];
    for y in 0..outH {
        let row = y * outW;
        for x in 0..outW {
            if isWithinMaskRadius(&solid, outW, outH, x as i32, y as i32, 1, 2) {
                let off = (row + x) * 4;
                framePx[off] = 255;
                framePx[off + 1] = 255;
                framePx[off + 2] = 255;
                framePx[off + 3] = 255;
            }
        }
    }

    Ok(Some(GeneratedSelectCardPair {
        width: outW as u32,
        height: outH as u32,
        selectRgba: innerPx,
        selectFrameRgba: framePx,
    }))
}

#[allow(clippy::too_many_arguments)]
fn buildMenuFrame(
    buf: &AssembledBuffer,
    minX: u32,
    minY: u32,
    cropW: u32,
    cropH: u32,
    intScale: i32,
    canvasW: i32,
    canvasH: i32,
    dstLeft: i32,
    dstBottom: i32,
) -> Vec<u8> {
    let cw = canvasW as usize;
    let ch = canvasH as usize;
    let mut px = vec![0u8; cw * ch * 4];

    // 1. 洞穴岩台椭圆接触阴影（按底部原点计算后映射到顶部原点行号，与 Unity 坐标逐像素一致）。
    let drawW = cropW as i32 * intScale;
    let drawH = cropH as i32 * intScale;
    let shadowCx = dstLeft as f32 + drawW as f32 * 0.48;
    let shadowCy = dstBottom as f32 + intScale as f32 * 1.2;
    let shadowRx = 20.0f32.max(drawW as f32 * 0.46);
    let shadowRy = 5.0f32.max(intScale as f32 * 3.0);
    let sy0 = ((shadowCy - shadowRy).floor() as i32).clamp(0, canvasH - 1);
    let sy1 = ((shadowCy + shadowRy).ceil() as i32).clamp(0, canvasH - 1);
    let sx0 = ((shadowCx - shadowRx).floor() as i32).clamp(0, canvasW - 1);
    let sx1 = ((shadowCx + shadowRx).ceil() as i32).clamp(0, canvasW - 1);

    for pyBottom in sy0..=sy1 {
        let dy = (pyBottom as f32 - shadowCy) / shadowRy;
        let topY = (canvasH - 1 - pyBottom) as usize;
        let row = topY * cw;
        for x in sx0..=sx1 {
            let dx = (x as f32 - shadowCx) / shadowRx;
            let d2 = dx * dx + dy * dy;
            if d2 >= 1.0 {
                continue;
            }
            let a = roundToInt((1.0 - d2) * 115.0).clamp(0, 255) as u8;
            let off = (row + x as usize) * 4;
            px[off] = 6;
            px[off + 1] = 10;
            px[off + 2] = 22;
            px[off + 3] = a;
        }
    }

    // 2. 最近邻整数倍绘制角色并叠加底部洞穴微暗渐变（0.86 -> 1.00）。
    let dstTop = canvasH - dstBottom - drawH;
    let bufW = buf.width as usize;
    for y in 0..cropH {
        let srcRow = (minY + y) as usize * bufW;
        let heightFrac = if cropH > 1 {
            1.0 - y as f32 / (cropH - 1) as f32
        } else {
            1.0
        };
        let caveShade = 0.86 + (1.00 - 0.86) * (heightFrac * 1.4).clamp(0.0, 1.0);
        let baseTopY = dstTop + y as i32 * intScale;

        for x in 0..cropW {
            let s = (srcRow + (minX + x) as usize) * 4;
            let a = buf.rgba[s + 3];
            if a < 12 {
                continue;
            }
            let col = [
                clampByte(buf.rgba[s] as f32 * caveShade),
                clampByte(buf.rgba[s + 1] as f32 * caveShade),
                clampByte(buf.rgba[s + 2] as f32 * caveShade),
                a,
            ];
            let baseDstX = dstLeft + x as i32 * intScale;
            for dy in 0..intScale {
                let topY = baseTopY + dy;
                if topY < 0 || topY >= canvasH {
                    continue;
                }
                let dRow = (topY as usize) * cw;
                for dx in 0..intScale {
                    let pxX = baseDstX + dx;
                    if pxX >= 0 && pxX < canvasW {
                        let off = (dRow + pxX as usize) * 4;
                        let blended = alphaBlend(
                            [px[off], px[off + 1], px[off + 2], px[off + 3]],
                            col,
                        );
                        px[off..off + 4].copy_from_slice(&blended);
                    }
                }
            }
        }
    }

    px
}

/// 严格对齐 `BuildMenuOutlineSprite`：在 `f0` 逻辑网格（`a >= 96`）上做 4 邻域 1 格空心膨胀后再按 `intScale` 放大。
#[allow(clippy::too_many_arguments)]
fn buildMenuOutline(
    buf: &AssembledBuffer,
    minX: u32,
    minY: u32,
    cropW: u32,
    cropH: u32,
    intScale: i32,
    canvasW: i32,
    canvasH: i32,
    dstLeft: i32,
    dstBottom: i32,
) -> Vec<u8> {
    let cwi = cropW as usize;
    let chi = cropH as usize;
    let bufW = buf.width as usize;
    let mut mask = vec![false; cwi * chi];

    for y in 0..chi {
        let srcRow = (minY as usize + y) * bufW;
        let mRow = y * cwi;
        for x in 0..cwi {
            mask[mRow + x] = buf.rgba[(srcRow + minX as usize + x) * 4 + 3] >= 96;
        }
    }

    let cw = canvasW as usize;
    let ch = canvasH as usize;
    let mut px = vec![0u8; cw * ch * 4];
    let drawH = cropH as i32 * intScale;
    let dstTop = canvasH - dstBottom - drawH;
    let cropWi = cropW as i32;
    let cropHi = cropH as i32;

    let isMask = |x: i32, y: i32| -> bool {
        x >= 0 && x < cropWi && y >= 0 && y < cropHi && mask[y as usize * cwi + x as usize]
    };

    for y in -1..=cropHi {
        let baseTopY = dstTop + y * intScale;
        for x in -1..=cropWi {
            if isMask(x, y) {
                continue;
            }
            let adj = isMask(x - 1, y) || isMask(x + 1, y) || isMask(x, y - 1) || isMask(x, y + 1);
            if !adj {
                continue;
            }
            let baseDstX = dstLeft + x * intScale;
            for dy in 0..intScale {
                let topY = baseTopY + dy;
                if topY < 0 || topY >= canvasH {
                    continue;
                }
                let dRow = (topY as usize) * cw;
                for dx in 0..intScale {
                    let pxX = baseDstX + dx;
                    if pxX >= 0 && pxX < canvasW {
                        let off = (dRow + pxX as usize) * 4;
                        px[off] = 255;
                        px[off + 1] = 255;
                        px[off + 2] = 255;
                        px[off + 3] = 255;
                    }
                }
            }
        }
    }

    px
}

fn isWithinMaskRadius(
    mask: &[bool],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    radius: i32,
    radiusSq: i32,
) -> bool {
    if mask[y as usize * w + x as usize] {
        return true;
    }
    let y0 = 0i32.max(y - radius);
    let y1 = (h as i32 - 1).min(y + radius);
    let x0 = 0i32.max(x - radius);
    let x1 = (w as i32 - 1).min(x + radius);
    for ny in y0..=y1 {
        let dy = ny - y;
        let row = ny as usize * w;
        for nx in x0..=x1 {
            let dx = nx - x;
            if dx * dx + dy * dy <= radiusSq && mask[row + nx as usize] {
                return true;
            }
        }
    }
    false
}

fn alphaBlend(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    if src[3] == 255 || dst[3] == 0 {
        return src;
    }
    let sa = src[3] as u32;
    let da = dst[3] as u32;
    let dstFactor = (da * (255 - sa) + 127) / 255;
    let outA = sa + dstFactor;
    if outA == 0 {
        return [0, 0, 0, 0];
    }
    let half = outA / 2;
    [
        (((src[0] as u32 * sa + dst[0] as u32 * dstFactor) + half) / outA).min(255) as u8,
        (((src[1] as u32 * sa + dst[1] as u32 * dstFactor) + half) / outA).min(255) as u8,
        (((src[2] as u32 * sa + dst[2] as u32 * dstFactor) + half) / outA).min(255) as u8,
        outA.min(255) as u8,
    ]
}

fn clampByte(v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        roundToInt(v).clamp(0, 255) as u8
    }
}
