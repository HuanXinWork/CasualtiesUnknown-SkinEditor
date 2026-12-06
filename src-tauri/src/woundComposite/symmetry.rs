// 医疗组合画布（264×248 逻辑空间）对称落笔展开与单步撤销调度。

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::imageOps;

use super::session::{HitInfo, WoundCompositeSession};
use super::{
    expandPolyline, WoundCompositeResponse, WoundPaintRequest, WoundPaintTool, COMP_H, COMP_W,
};

/// 在组合画布逻辑坐标空间展开对称笔触；复用 `session.activeStroke` 聚合单步 `UndoStep`
/// 与 `softCoverage`（`max` 覆盖），避免跨轴及 `mirror == true` 共用四肢贴图时柔边双倍叠深。
pub(super) fn applyPaintWithSymmetry(
    session: &mut WoundCompositeSession,
    req: &WoundPaintRequest,
) -> WoundCompositeResponse {
    if req.points.is_empty() {
        return session.buildPatchResponse(&BTreeSet::new(), None);
    }
    let managedLocally = session.hasNoActiveStroke();
    if managedLocally {
        session.beginStroke();
    }

    let mut changedKeys = BTreeSet::new();
    let mut lastHit: Option<(String, u32, u32)> = None;
    let locked = req
        .lockedPart
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match req.tool {
        WoundPaintTool::Fill => {
            let pt = req.points[0];
            if let Some(primary) = session.resolveHit(pt.x, pt.y, req.channel, locked, req.mirror) {
                lastHit = Some((primary.partId, primary.lx, primary.ly));
            }
            // 先基于同一份落笔前缓冲解析并去重所有种子命中，再统一泛洪，避免镜像侧命中漂移。
            let mut seenTargets: HashSet<(String, u32, u32)> = HashSet::new();
            let mut planned: Vec<HitInfo> = Vec::new();
            for (sx, sy) in imageOps::expandPoints(pt.x, pt.y, COMP_W, COMP_H, req.symmetry) {
                let Some(hit) = session.resolveHit(sx, sy, req.channel, locked, req.mirror) else {
                    continue;
                };
                if seenTargets.insert((hit.key.clone(), hit.lx, hit.ly)) {
                    planned.push(hit);
                }
            }
            for hit in planned {
                if session.applyFloodFill(&hit, req.color) {
                    changedKeys.insert(hit.key);
                }
            }
        }
        WoundPaintTool::Brush | WoundPaintTool::Eraser => {
            let brushSize = req.radius.clamp(1, 32) as u8;
            let fillPixel = if req.tool == WoundPaintTool::Eraser {
                [0, 0, 0, 0]
            } else {
                req.color
            };
            // 先在落笔前缓冲上解析全部主/镜像像素并按 (key, lx, ly) 去重，防止 mirror==true 橡皮穿透重叠下层拆件。
            let mut seenCoords: HashSet<(i32, i32)> = HashSet::new();
            let mut seenTargets: HashSet<(String, u32, u32)> = HashSet::new();
            let mut planned: Vec<HitInfo> = Vec::new();
            for (px, py) in expandPolyline(&req.points) {
                if let Some(h) = session.resolveHit(px, py, req.channel, locked, req.mirror) {
                    lastHit = Some((h.partId, h.lx, h.ly));
                }
                let rects =
                    imageOps::expandBrushRects(COMP_W, COMP_H, px, py, brushSize, req.symmetry);
                for (x0, y0, x1, y1) in rects {
                    for gy in (y0 as i32)..(y1 as i32) {
                        for gx in (x0 as i32)..(x1 as i32) {
                            if !seenCoords.insert((gx, gy)) {
                                continue;
                            }
                            let Some(hit) =
                                session.resolveHit(gx, gy, req.channel, locked, req.mirror)
                            else {
                                continue;
                            };
                            if seenTargets.insert((hit.key.clone(), hit.lx, hit.ly)) {
                                planned.push(hit);
                            }
                        }
                    }
                }
            }
            for hit in planned {
                if session.writeHardPixel(&hit, fillPixel) {
                    changedKeys.insert(hit.key);
                }
            }
        }
        WoundPaintTool::SoftBrush => {
            let radiusF = (req.radius.clamp(1, 32) as f32) / 2.0;
            let hardness = req.hardness.unwrap_or(128);
            let inner = (radiusF * (hardness as f32 / 255.0))
                .min(radiusF - 0.5)
                .max(0.0);
            let feather = (radiusF - inner).max(0.5);
            // 先基于落笔前缓冲聚合每个 (key, lx, ly) 的最大覆盖率，再统一混合写入。
            let mut maxCoordCov: HashMap<(i32, i32), u8> = HashMap::new();
            for (px, py) in expandPolyline(&req.points) {
                if let Some(h) = session.resolveHit(px, py, req.channel, locked, req.mirror) {
                    lastHit = Some((h.partId, h.lx, h.ly));
                }
                for (sx, sy) in
                    imageOps::expandStampCenters(px, py, COMP_W, COMP_H, req.symmetry)
                {
                    let x0 = (sx as f32 - radiusF).floor() as i32;
                    let y0 = (sy as f32 - radiusF).floor() as i32;
                    let x1 = (sx as f32 + radiusF).ceil() as i32;
                    let y1 = (sy as f32 + radiusF).ceil() as i32;
                    let (cxf, cyf) = (sx as f32 + 0.5, sy as f32 + 0.5);
                    for gy in y0..=y1 {
                        for gx in x0..=x1 {
                            let dist = ((gx as f32 + 0.5 - cxf).powi(2)
                                + (gy as f32 + 0.5 - cyf).powi(2))
                            .sqrt();
                            if dist > radiusF {
                                continue;
                            }
                            let t = if dist <= inner {
                                1.0
                            } else {
                                1.0 - (dist - inner) / feather
                            };
                            let cov = (t.clamp(0.0, 1.0) * 255.0).round() as u8;
                            if cov == 0 {
                                continue;
                            }
                            maxCoordCov
                                .entry((gx, gy))
                                .and_modify(|prev| *prev = (*prev).max(cov))
                                .or_insert(cov);
                        }
                    }
                }
            }
            let mut planned: HashMap<(String, u32, u32), (HitInfo, u8)> = HashMap::new();
            for ((gx, gy), cov) in maxCoordCov {
                let Some(hit) = session.resolveHit(gx, gy, req.channel, locked, req.mirror) else {
                    continue;
                };
                let targetKey = (hit.key.clone(), hit.lx, hit.ly);
                planned
                    .entry(targetKey)
                    .and_modify(|(_, prev)| *prev = (*prev).max(cov))
                    .or_insert((hit, cov));
            }
            for (_, (hit, cov)) in planned {
                if session.writeSoftPixel(&hit, cov, req.color) {
                    changedKeys.insert(hit.key);
                }
            }
        }
    }

    if managedLocally {
        session.finalizeStroke();
    }
    session.buildPatchResponse(&changedKeys, lastHit)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use crate::imageOps::{SymmetryMode, SymmetrySpec};
    use crate::woundView::WOUND_LAYOUT;

    use super::super::session::{WoundBuffer, WoundCompositeSession};
    use super::super::{
        slotTopLeft, WoundChannel, WoundPaintRequest, WoundPaintTool, WoundPoint,
        OVERLAY_DISFIGURED, OVERLAY_EYE_GONE,
    };

    fn makeBlankSession() -> WoundCompositeSession {
        let mut buffers = BTreeMap::new();
        for layout in WOUND_LAYOUT {
            let empty = |w: u32, h: u32| WoundBuffer {
                width: w,
                height: h,
                pixels: vec![0u8; (w as usize) * (h as usize) * 4],
            };
            buffers.insert(layout.midName.to_string(), empty(layout.baseW, layout.baseH));
            buffers.insert(layout.outName.to_string(), empty(layout.baseW, layout.baseH));
        }
        buffers.insert(
            OVERLAY_DISFIGURED.to_string(),
            WoundBuffer {
                width: 46,
                height: 45,
                pixels: vec![0u8; 46 * 45 * 4],
            },
        );
        buffers.insert(
            OVERLAY_EYE_GONE.to_string(),
            WoundBuffer {
                width: 46,
                height: 45,
                pixels: vec![0u8; 46 * 45 * 4],
            },
        );
        WoundCompositeSession::new("test::common".into(), PathBuf::from("."), buffers)
    }

    fn px(session: &WoundCompositeSession, key: &str, x: u32, y: u32) -> [u8; 4] {
        let b = &session.buffers[key];
        let i = ((y * b.width + x) * 4) as usize;
        [b.pixels[i], b.pixels[i + 1], b.pixels[i + 2], b.pixels[i + 3]]
    }

    fn req(
        tool: WoundPaintTool,
        channel: WoundChannel,
        pt: (i32, i32),
        color: [u8; 4],
        radius: u32,
        mirror: bool,
        lockedPart: Option<&str>,
        symmetry: Option<SymmetrySpec>,
    ) -> WoundPaintRequest {
        WoundPaintRequest {
            tool,
            channel,
            points: vec![WoundPoint { x: pt.0, y: pt.1 }],
            color,
            radius,
            hardness: (tool == WoundPaintTool::SoftBrush).then_some(64),
            lockedPart: lockedPart.map(str::to_string),
            mirror,
            symmetry,
        }
    }

    #[test]
    fn centerPartsHeadAndThoraxSupportXYXyAndOffAxis() {
        let mut session = makeBlankSession();
        let head = WOUND_LAYOUT.iter().find(|p| p.id == "head").unwrap();
        let (hx, hy) = slotTopLeft(head.cx, head.cy, head.baseW, head.baseH);
        // head 46×45，rx=109..155，默认 axisX2=264 关于中缝对称。
        let red = [220, 30, 40, 255];
        session.applyPaint(&req(
            WoundPaintTool::Brush,
            WoundChannel::Middle,
            (hx + 5, hy + 10),
            red,
            1,
            true,
            None,
            Some(SymmetrySpec {
                mode: SymmetryMode::X,
                axisX2: None,
                axisY2: None,
            }),
        ));
        assert_eq!(px(&session, "headMiddle", 5, 10), red);
        assert_eq!(px(&session, "headMiddle", 40, 10), red);

        // disfigured 叠加层同样支持 X 镜像。
        session.applyPaint(&req(
            WoundPaintTool::Brush,
            WoundChannel::Disfigured,
            (hx + 3, hy + 4),
            red,
            1,
            true,
            None,
            Some(SymmetrySpec {
                mode: SymmetryMode::X,
                axisX2: None,
                axisY2: None,
            }),
        ));
        assert_eq!(px(&session, OVERLAY_DISFIGURED, 3, 4), red);
        assert_eq!(px(&session, OVERLAY_DISFIGURED, 42, 4), red);

        // thorax 38×33 + 自定义偏心 XY 轴（穿过 thorax 局部 y=16.5 -> axisY2 = 2*(ty+16)+1，x 偏心到 tx+10）
        let thorax = WOUND_LAYOUT.iter().find(|p| p.id == "thorax").unwrap();
        let (tx, ty) = slotTopLeft(thorax.cx, thorax.cy, thorax.baseW, thorax.baseH);
        let blue = [20, 80, 240, 255];
        let axisX2 = (tx + 10) * 2;
        let axisY2 = (ty + 16) * 2 + 1;
        session.applyPaint(&req(
            WoundPaintTool::Brush,
            WoundChannel::Middle,
            (tx + 6, ty + 10),
            blue,
            1,
            true,
            Some("thorax"),
            Some(SymmetrySpec {
                mode: SymmetryMode::Xy,
                axisX2: Some(axisX2),
                axisY2: Some(axisY2),
            }),
        ));
        // 局部 x: 6 <-> 20 - 1 - 6 = 13；局部 y: 10 <-> 33 - 1 - 10 = 22
        for &(lx, ly) in &[(6, 10), (13, 10), (6, 22), (13, 22)] {
            assert_eq!(px(&session, "thoraxMiddle", lx, ly), blue);
        }
    }

    #[test]
    fn pairedLimbSoftBrushWithMirrorTrueDoesNotDoubleDarken() {
        let arm = WOUND_LAYOUT.iter().find(|p| p.id == "arm").unwrap();
        let (ax, ay) = slotTopLeft(arm.cx, arm.cy, arm.baseW, arm.baseH);
        let semi = [255, 40, 40, 120];
        let pt = (ax + 12, ay + 10);

        let mut plain = makeBlankSession();
        plain.applyPaint(&req(
            WoundPaintTool::SoftBrush,
            WoundChannel::Middle,
            pt,
            semi,
            6,
            true,
            Some("arm"),
            None,
        ));

        let mut sym = makeBlankSession();
        sym.applyPaint(&req(
            WoundPaintTool::SoftBrush,
            WoundChannel::Middle,
            pt,
            semi,
            6,
            true,
            Some("arm"),
            Some(SymmetrySpec {
                mode: SymmetryMode::X,
                axisX2: None,
                axisY2: None,
            }),
        ));
        // mirror==true 时左右共用 armMiddle，开启默认中轴 X 镜像必须与单侧柔边像素完全一致，不叠深。
        assert_eq!(sym.buffers["armMiddle"].pixels, plain.buffers["armMiddle"].pixels);
        assert!(!sym.buffers.contains_key("armMiddleR"));

        // mirror==false 时镜像落笔同步写入独立 armMiddleR 贴图。
        let mut indep = makeBlankSession();
        indep.applyPaint(&req(
            WoundPaintTool::Brush,
            WoundChannel::Middle,
            pt,
            [10, 200, 30, 255],
            1,
            false,
            Some("arm"),
            Some(SymmetrySpec {
                mode: SymmetryMode::X,
                axisX2: None,
                axisY2: None,
            }),
        ));
        assert_eq!(px(&indep, "armMiddle", 12, 10), [10, 200, 30, 255]);
        assert_eq!(px(&indep, "armMiddleR", 12, 10), [10, 200, 30, 255]);
    }

    #[test]
    fn fillSymmetryIsSingleUndoStepAndRespectsLockedPart() {
        let mut session = makeBlankSession();
        let head = WOUND_LAYOUT.iter().find(|p| p.id == "head").unwrap();
        let (hx, hy) = slotTopLeft(head.cx, head.cy, head.baseW, head.baseH);
        // 在 headMiddle 中间画竖墙隔开左右两个透明区域。
        let hb = session.buffers.get_mut("headMiddle").unwrap();
        for y in 0..hb.height {
            for x in [22u32, 23u32] {
                let i = ((y * hb.width + x) * 4) as usize;
                hb.pixels[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        let before = session.buffers["headMiddle"].pixels.clone();

        let resp = session.applyPaint(&req(
            WoundPaintTool::Fill,
            WoundChannel::Middle,
            (hx + 4, hy + 4),
            [100, 150, 200, 255],
            1,
            true,
            Some("head"),
            Some(SymmetrySpec {
                mode: SymmetryMode::X,
                axisX2: None,
                axisY2: None,
            }),
        ));
        assert!(resp.canUndo);
        assert_eq!(px(&session, "headMiddle", 4, 4), [100, 150, 200, 255]);
        assert_eq!(px(&session, "headMiddle", 41, 4), [100, 150, 200, 255]);
        assert_eq!(session.undoStack.len(), 1);

        let afterUndo = session.undo();
        assert!(!afterUndo.canUndo);
        assert_eq!(session.buffers["headMiddle"].pixels, before);
    }

    #[test]
    fn independentRightLimbClonesPreStrokeBaseForBrushSoftBrushAndFill() {
        let arm = WOUND_LAYOUT.iter().find(|p| p.id == "arm").unwrap();
        let (ax, ay) = slotTopLeft(arm.cx, arm.cy, arm.baseW, arm.baseH);
        let pt = (ax + 10, ay + 10);
        let xSym = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });

        // 1) 硬笔：首次镜像绘制必须创建 armMiddleR、返回 patch、登记 dirtyFiles，并单步撤销移除 *R。
        let mut hard = makeBlankSession();
        assert!(!hard.buffers.contains_key("armMiddleR"));
        let red = [200, 40, 50, 255];
        let hardResp = hard.applyPaint(&req(
            WoundPaintTool::Brush,
            WoundChannel::Middle,
            pt,
            red,
            1,
            false,
            Some("arm"),
            xSym,
        ));
        assert!(hard.buffers.contains_key("armMiddleR"));
        assert_eq!(px(&hard, "armMiddle", 10, 10), red);
        assert_eq!(px(&hard, "armMiddleR", 10, 10), red);
        assert!(hardResp.buffers.iter().any(|b| b.key == "armMiddleR"));
        assert!(hardResp.dirtyFiles.iter().any(|k| k == "armMiddleR"));
        hard.undo();
        assert!(!hard.buffers.contains_key("armMiddleR"));
        assert_eq!(px(&hard, "armMiddle", 10, 10), [0, 0, 0, 0]);

        // 2) 柔笔：armMiddleR 从笔前透明基线克隆，alpha 不得双倍叠深（必须与 armMiddle 完全一致且 <= 120）。
        let mut soft = makeBlankSession();
        let semi = [255, 20, 20, 120];
        let softResp = soft.applyPaint(&req(
            WoundPaintTool::SoftBrush,
            WoundChannel::Middle,
            pt,
            semi,
            6,
            false,
            Some("arm"),
            xSym,
        ));
        assert!(soft.buffers.contains_key("armMiddleR"));
        assert!(softResp.buffers.iter().any(|b| b.key == "armMiddleR"));
        assert_eq!(soft.buffers["armMiddleR"].pixels, soft.buffers["armMiddle"].pixels);
        assert_eq!(px(&soft, "armMiddleR", 10, 10)[3], 120);
        soft.undo();
        assert!(!soft.buffers.contains_key("armMiddleR"));

        // 3) 填充：armMiddleR 不得读到左肢刚填好的颜色而跳过创建 *R。
        let mut fill = makeBlankSession();
        let green = [20, 180, 60, 255];
        let fillResp = fill.applyPaint(&req(
            WoundPaintTool::Fill,
            WoundChannel::Middle,
            pt,
            green,
            1,
            false,
            Some("arm"),
            xSym,
        ));
        assert!(fill.buffers.contains_key("armMiddleR"));
        assert!(fillResp.buffers.iter().any(|b| b.key == "armMiddleR"));
        assert!(fillResp.dirtyFiles.iter().any(|k| k == "armMiddleR"));
        assert_eq!(px(&fill, "armMiddle", 0, 0), green);
        assert_eq!(px(&fill, "armMiddleR", 0, 0), green);
        fill.undo();
        assert!(!fill.buffers.contains_key("armMiddleR"));
        assert_eq!(px(&fill, "armMiddle", 0, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn sharedLimbSymmetryEraserDoesNotPenetrateLowerOverlappingPart() {
        let mut session = makeBlankSession();
        let foot = WOUND_LAYOUT.iter().find(|p| p.id == "foot").unwrap();
        let crus = WOUND_LAYOUT.iter().find(|p| p.id == "crus").unwrap();
        let (fx, fy) = slotTopLeft(foot.cx, foot.cy, foot.baseW, foot.baseH);
        let (cx, cy) = slotTopLeft(crus.cx, crus.cy, crus.baseW, crus.baseH);
        // 找到左侧 foot 与 crus 的实际重叠逻辑坐标（foot zOrder=20 高于 crus zOrder=19）。
        let ox = fx.max(cx);
        let oy = fy.max(cy);
        assert!(ox < (fx + foot.baseW as i32).min(cx + crus.baseW as i32));
        assert!(oy < (fy + foot.baseH as i32).min(cy + crus.baseH as i32));

        let flx = (ox - fx) as u32;
        let fly = (oy - fy) as u32;
        let clx = (ox - cx) as u32;
        let cly = (oy - cy) as u32;
        let opaque = [180, 140, 120, 255];
        {
            let fb = session.buffers.get_mut("footMiddle").unwrap();
            let i = ((fly * fb.width + flx) * 4) as usize;
            fb.pixels[i..i + 4].copy_from_slice(&opaque);
        }
        {
            let cb = session.buffers.get_mut("crusMiddle").unwrap();
            let i = ((cly * cb.width + clx) * 4) as usize;
            cb.pixels[i..i + 4].copy_from_slice(&opaque);
        }

        let resp = session.applyPaint(&req(
            WoundPaintTool::Eraser,
            WoundChannel::Middle,
            (ox, oy),
            [0, 0, 0, 0],
            1,
            true,
            None,
            Some(SymmetrySpec {
                mode: SymmetryMode::X,
                axisX2: None,
                axisY2: None,
            }),
        ));
        assert_eq!(px(&session, "footMiddle", flx, fly), [0, 0, 0, 0]);
        assert_eq!(px(&session, "crusMiddle", clx, cly), opaque);
        assert!(!resp.dirtyFiles.iter().any(|k| k == "crusMiddle"));
    }

    #[test]
    fn crossBatchStrokeSymmetryEraserDoesNotPenetrateLowerPart() {
        let mut session = makeBlankSession();
        let foot = WOUND_LAYOUT.iter().find(|p| p.id == "foot").unwrap();
        let crus = WOUND_LAYOUT.iter().find(|p| p.id == "crus").unwrap();
        let (fx, fy) = slotTopLeft(foot.cx, foot.cy, foot.baseW, foot.baseH);
        let (cx, cy) = slotTopLeft(crus.cx, crus.cy, crus.baseW, crus.baseH);
        let pts = [(115, 188), (116, 188)];
        let opaque = [180, 140, 120, 255];
        for (gx, gy) in pts {
            assert!(gx >= fx && gx < fx + foot.baseW as i32 && gy >= fy && gy < fy + foot.baseH as i32);
            assert!(gx >= cx && gx < cx + crus.baseW as i32 && gy >= cy && gy < cy + crus.baseH as i32);
            let fb = session.buffers.get_mut("footMiddle").unwrap();
            let fi = (((gy - fy) as u32 * fb.width + (gx - fx) as u32) * 4) as usize;
            fb.pixels[fi..fi + 4].copy_from_slice(&opaque);
            let cb = session.buffers.get_mut("crusMiddle").unwrap();
            let ci = (((gy - cy) as u32 * cb.width + (gx - cx) as u32) * 4) as usize;
            cb.pixels[ci..ci + 4].copy_from_slice(&opaque);
        }
        let xSym = Some(SymmetrySpec {
            mode: SymmetryMode::X,
            axisX2: None,
            axisY2: None,
        });

        session.beginStroke();
        session.applyPaint(&WoundPaintRequest {
            tool: WoundPaintTool::Eraser,
            channel: WoundChannel::Middle,
            points: vec![WoundPoint { x: 115, y: 188 }],
            color: [0, 0, 0, 0],
            radius: 1,
            hardness: None,
            lockedPart: None,
            mirror: true,
            symmetry: xSym,
        });
        // 第 2 批模拟前端续笔重送衔接点 (115, 188) 并拖向 (116, 188)。
        let resp2 = session.applyPaint(&WoundPaintRequest {
            tool: WoundPaintTool::Eraser,
            channel: WoundChannel::Middle,
            points: vec![
                WoundPoint { x: 115, y: 188 },
                WoundPoint { x: 116, y: 188 },
            ],
            color: [0, 0, 0, 0],
            radius: 1,
            hardness: None,
            lockedPart: None,
            mirror: true,
            symmetry: xSym,
        });
        session.finalizeStroke();

        for (gx, gy) in pts {
            assert_eq!(px(&session, "footMiddle", (gx - fx) as u32, (gy - fy) as u32), [0, 0, 0, 0]);
            assert_eq!(px(&session, "crusMiddle", (gx - cx) as u32, (gy - cy) as u32), opaque);
        }
        assert!(!resp2.dirtyFiles.iter().any(|k| k == "crusMiddle"));
        assert_eq!(session.undoStack.len(), 1);
    }
}
