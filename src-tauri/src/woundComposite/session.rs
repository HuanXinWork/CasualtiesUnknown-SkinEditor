// 医疗面板组合直绘会话状态：命中归属、Bresenham 绘制、居中扩边、外框生成与 50 步撤销重做。
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;

use crate::apiLayer::ApiError;
use crate::autoGen::woundBody;
use crate::imageOps;
use crate::woundView::{WoundPartLayout, WOUND_LAYOUT};

use super::{
    blendSoftOver, encodePatch, expandPolyline, hasColoredPixels, slotTopLeft, WoundBufferPatch,
    WoundChannel, WoundCompositeResponse, WoundPaintRequest, WoundPaintTool, WoundPartState,
    COMP_CX, COMP_CY, COMP_H, COMP_W, MAX_UNDO_STEPS, OVERLAY_DISFIGURED, OVERLAY_EYE_GONE,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WoundBuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone)]
pub(super) struct UndoStep {
    beforeSeq: u64,
    afterSeq: u64,
    beforeBuffers: BTreeMap<String, Option<WoundBuffer>>,
    afterBuffers: BTreeMap<String, Option<WoundBuffer>>,
    beforeDirty: BTreeSet<String>,
    afterDirty: BTreeSet<String>,
}

#[derive(Debug, Clone)]
struct ActiveCompositeStroke {
    beforeSeq: u64,
    beforeDirty: BTreeSet<String>,
    beforeBuffers: BTreeMap<String, Option<WoundBuffer>>,
    /// 柔笔单笔基准像素快照（含首次克隆出的 `*R` 初始像素），防止同笔反复扫过叠深。
    softBaselines: HashMap<String, Vec<u8>>,
    softCoverage: HashMap<String, Vec<u8>>,
}

pub(super) struct WoundCompositeSession {
    pub sessionKey: String,
    pub skinDir: PathBuf,
    pub buffers: BTreeMap<String, WoundBuffer>,
    pub dirtyFiles: BTreeSet<String>,
    pub undoStack: VecDeque<UndoStep>,
    pub redoStack: Vec<UndoStep>,
    activeStroke: Option<ActiveCompositeStroke>,
    pub currentSeq: u64,
    pub savedSeq: u64,
    nextSeq: u64,
}

#[derive(Debug, Clone)]
struct HitInfo {
    partId: String,
    key: String,
    baseKey: String,
    lx: u32,
    ly: u32,
}

impl WoundCompositeSession {
    pub(super) fn new(
        sessionKey: String,
        skinDir: PathBuf,
        buffers: BTreeMap<String, WoundBuffer>,
    ) -> Self {
        Self {
            sessionKey,
            skinDir,
            buffers,
            dirtyFiles: BTreeSet::new(),
            undoStack: VecDeque::new(),
            redoStack: Vec::new(),
            activeStroke: None,
            currentSeq: 0,
            savedSeq: 0,
            nextSeq: 0,
        }
    }

    pub(super) fn beginStroke(&mut self) {
        if self.activeStroke.is_some() {
            self.finalizeStroke();
        }
        self.activeStroke = Some(ActiveCompositeStroke {
            beforeSeq: self.currentSeq,
            beforeDirty: self.dirtyFiles.clone(),
            beforeBuffers: BTreeMap::new(),
            softBaselines: HashMap::new(),
            softCoverage: HashMap::new(),
        });
    }

    pub(super) fn finalizeStroke(&mut self) {
        let Some(stroke) = self.activeStroke.take() else {
            return;
        };
        if stroke.beforeBuffers.is_empty() {
            return;
        }
        let mut afterBuffers = BTreeMap::new();
        let mut anyDiff = false;
        for (k, beforeVal) in &stroke.beforeBuffers {
            let afterVal = self.buffers.get(k).cloned();
            if &afterVal != beforeVal {
                anyDiff = true;
            }
            afterBuffers.insert(k.clone(), afterVal);
        }
        if !anyDiff {
            return;
        }
        self.nextSeq = self.nextSeq.saturating_add(1);
        self.currentSeq = self.nextSeq;
        self.pushUndoStep(UndoStep {
            beforeSeq: stroke.beforeSeq,
            afterSeq: self.currentSeq,
            beforeBuffers: stroke.beforeBuffers,
            afterBuffers,
            beforeDirty: stroke.beforeDirty,
            afterDirty: self.dirtyFiles.clone(),
        });
    }

    fn pushUndoStep(&mut self, step: UndoStep) {
        self.redoStack.clear();
        if self.undoStack.len() >= MAX_UNDO_STEPS {
            self.undoStack.pop_front();
        }
        self.undoStack.push_back(step);
    }

    pub(super) fn applyPaint(&mut self, req: &WoundPaintRequest) -> WoundCompositeResponse {
        if req.points.is_empty() {
            return self.buildPatchResponse(&BTreeSet::new(), None);
        }
        let managedLocally = self.activeStroke.is_none();
        if managedLocally {
            self.beginStroke();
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
                if let Some(hit) = self.resolveHit(pt.x, pt.y, req.channel, locked, req.mirror) {
                    lastHit = Some((hit.partId.clone(), hit.lx, hit.ly));
                    if self.applyFloodFill(&hit, req.color) {
                        changedKeys.insert(hit.key);
                    }
                }
            }
            WoundPaintTool::Brush | WoundPaintTool::Eraser => {
                let brushSize = req.radius.clamp(1, 32) as i32;
                let half = brushSize / 2;
                let fillPixel = if req.tool == WoundPaintTool::Eraser {
                    [0, 0, 0, 0]
                } else {
                    req.color
                };
                for (px, py) in expandPolyline(&req.points) {
                    if let Some(h) = self.resolveHit(px, py, req.channel, locked, req.mirror) {
                        lastHit = Some((h.partId, h.lx, h.ly));
                    }
                    let (x0, y0) = (px - half, py - half);
                    for gy in y0..(y0 + brushSize) {
                        for gx in x0..(x0 + brushSize) {
                            let Some(hit) =
                                self.resolveHit(gx, gy, req.channel, locked, req.mirror)
                            else {
                                continue;
                            };
                            if self.writeHardPixel(&hit, fillPixel) {
                                changedKeys.insert(hit.key);
                            }
                        }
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
                for (px, py) in expandPolyline(&req.points) {
                    if let Some(h) = self.resolveHit(px, py, req.channel, locked, req.mirror) {
                        lastHit = Some((h.partId, h.lx, h.ly));
                    }
                    let x0 = (px as f32 - radiusF).floor() as i32;
                    let y0 = (py as f32 - radiusF).floor() as i32;
                    let x1 = (px as f32 + radiusF).ceil() as i32;
                    let y1 = (py as f32 + radiusF).ceil() as i32;
                    let (cxf, cyf) = (px as f32 + 0.5, py as f32 + 0.5);
                    for gy in y0..=y1 {
                        for gx in x0..=x1 {
                            let dist = ((gx as f32 + 0.5 - cxf).powi(2)
                                + (gy as f32 + 0.5 - cyf).powi(2))
                            .sqrt();
                            if dist > radiusF {
                                continue;
                            }
                            let t = if dist <= inner { 1.0 } else { 1.0 - (dist - inner) / feather };
                            let cov = (t.clamp(0.0, 1.0) * 255.0).round() as u8;
                            if cov == 0 {
                                continue;
                            }
                            let Some(hit) =
                                self.resolveHit(gx, gy, req.channel, locked, req.mirror)
                            else {
                                continue;
                            };
                            if self.writeSoftPixel(&hit, cov, req.color) {
                                changedKeys.insert(hit.key);
                            }
                        }
                    }
                }
            }
        }

        if managedLocally {
            self.finalizeStroke();
        }
        self.buildPatchResponse(&changedKeys, lastHit)
    }

    fn ensureMutableBuffer(&mut self, key: &str, baseKey: &str) -> bool {
        if let Some(stroke) = self.activeStroke.as_mut() {
            stroke
                .beforeBuffers
                .entry(key.to_string())
                .or_insert_with(|| self.buffers.get(key).cloned());
        }
        if !self.buffers.contains_key(key) {
            let Some(cloned) = self.buffers.get(baseKey).cloned() else {
                return false;
            };
            self.buffers.insert(key.to_string(), cloned);
        }
        true
    }

    fn writeHardPixel(&mut self, hit: &HitInfo, color: [u8; 4]) -> bool {
        if !self.ensureMutableBuffer(&hit.key, &hit.baseKey) {
            return false;
        }
        let Some(buf) = self.buffers.get_mut(&hit.key) else {
            return false;
        };
        if hit.lx >= buf.width || hit.ly >= buf.height {
            return false;
        }
        let off = ((hit.ly as usize) * (buf.width as usize) + (hit.lx as usize)) * 4;
        if buf.pixels[off..off + 4] == color {
            return false;
        }
        buf.pixels[off..off + 4].copy_from_slice(&color);
        self.dirtyFiles.insert(hit.key.clone());
        true
    }

    fn writeSoftPixel(&mut self, hit: &HitInfo, cov: u8, color: [u8; 4]) -> bool {
        if !self.ensureMutableBuffer(&hit.key, &hit.baseKey) {
            return false;
        }
        let Some((w, h)) = self.buffers.get(&hit.key).map(|b| (b.width, b.height)) else {
            return false;
        };
        if hit.lx >= w || hit.ly >= h {
            return false;
        }
        let pi = (hit.ly as usize) * (w as usize) + (hit.lx as usize);
        let total = (w as usize) * (h as usize);
        let newCov = {
            let Some(stroke) = self.activeStroke.as_mut() else {
                return false;
            };
            let currentPixels = &self.buffers[&hit.key].pixels;
            stroke
                .softBaselines
                .entry(hit.key.clone())
                .or_insert_with(|| currentPixels.clone());
            let covBuf = stroke
                .softCoverage
                .entry(hit.key.clone())
                .or_insert_with(|| vec![0u8; total]);
            if covBuf.len() < total {
                covBuf.resize(total, 0);
            }
            if cov <= covBuf[pi] {
                return false;
            }
            covBuf[pi] = cov;
            cov
        };
        let baselinePixel = {
            let base = &self.activeStroke.as_ref().unwrap().softBaselines[&hit.key];
            let off = pi * 4;
            [base[off], base[off + 1], base[off + 2], base[off + 3]]
        };
        let blended = blendSoftOver(baselinePixel, color, newCov);
        let buf = self.buffers.get_mut(&hit.key).unwrap();
        let off = pi * 4;
        if buf.pixels[off..off + 4] == blended {
            return false;
        }
        buf.pixels[off..off + 4].copy_from_slice(&blended);
        self.dirtyFiles.insert(hit.key.clone());
        true
    }

    fn applyFloodFill(&mut self, hit: &HitInfo, color: [u8; 4]) -> bool {
        let Some(srcBuf) = self
            .buffers
            .get(&hit.key)
            .or_else(|| self.buffers.get(&hit.baseKey))
            .cloned()
        else {
            return false;
        };
        let mut candidate = srcBuf.pixels.clone();
        let diff = imageOps::applyFill(
            &mut candidate,
            srcBuf.width,
            srcBuf.height,
            hit.lx as i32,
            hit.ly as i32,
            color,
            0,
        );
        if diff.width == 0 || diff.height == 0 || !self.ensureMutableBuffer(&hit.key, &hit.baseKey) {
            return false;
        }
        if let Some(buf) = self.buffers.get_mut(&hit.key) {
            buf.pixels = candidate;
            self.dirtyFiles.insert(hit.key.clone());
            return true;
        }
        false
    }

    fn resolveHit(
        &self,
        gx: i32,
        gy: i32,
        channel: WoundChannel,
        lockedPart: Option<&str>,
        mirror: bool,
    ) -> Option<HitInfo> {
        if matches!(channel, WoundChannel::Disfigured | WoundChannel::Eyegone) {
            let key = if channel == WoundChannel::Disfigured {
                OVERLAY_DISFIGURED
            } else {
                OVERLAY_EYE_GONE
            };
            let head = WOUND_LAYOUT.iter().find(|p| p.id == "head")?;
            let buf = self.buffers.get(key)?;
            let (rx, ry) = slotTopLeft(head.cx, head.cy, buf.width, buf.height);
            if gx < rx || gy < ry || gx >= rx + buf.width as i32 || gy >= ry + buf.height as i32 {
                return None;
            }
            return Some(HitInfo {
                partId: key.to_string(),
                key: key.to_string(),
                baseKey: key.to_string(),
                lx: (gx - rx) as u32,
                ly: (gy - ry) as u32,
            });
        }

        let mut best: Option<((bool, bool, i32), HitInfo)> = None;
        for layout in WOUND_LAYOUT {
            if lockedPart.is_some_and(|id| layout.id != id) {
                continue;
            }
            let baseKey = match channel {
                WoundChannel::Middle => layout.midName,
                WoundChannel::Outline => layout.outName,
                _ => continue,
            };
            let sides: &[(f32, bool)] = if layout.paired {
                &[(layout.cx, false), (-layout.cx, true)]
            } else {
                &[(layout.cx, false)]
            };
            for &(slotCx, isRight) in sides {
                let targetKey = if isRight && !mirror {
                    format!("{}R", baseKey)
                } else {
                    baseKey.to_string()
                };
                // 右侧非镜像首次绘制前 `*R` 尚未克隆，读基线时回退基础拆件以获取尺寸与像素透明度。
                let readBuf = self
                    .buffers
                    .get(&targetKey)
                    .or_else(|| self.buffers.get(baseKey))?;
                let (rx, ry) = slotTopLeft(slotCx, layout.cy, readBuf.width, readBuf.height);
                if gx < rx
                    || gy < ry
                    || gx >= rx + readBuf.width as i32
                    || gy >= ry + readBuf.height as i32
                {
                    continue;
                }
                let dx = (gx - rx) as u32;
                let dy = (gy - ry) as u32;
                let lx = if isRight { readBuf.width - 1 - dx } else { dx };
                let ly = dy;

                let (coreX, coreY) = slotTopLeft(slotCx, layout.cy, layout.baseW, layout.baseH);
                let inCore = gx >= coreX
                    && gy >= coreY
                    && gx < coreX + layout.baseW as i32
                    && gy < coreY + layout.baseH as i32;
                let alpha = readBuf.pixels[((ly as usize) * (readBuf.width as usize) + (lx as usize)) * 4 + 3];
                let rank = (inCore, alpha > 20, layout.zOrder);
                if best.as_ref().is_none_or(|(bestRank, _)| rank > *bestRank) {
                    best = Some((
                        rank,
                        HitInfo {
                            partId: layout.id.to_string(),
                            key: targetKey,
                            baseKey: baseKey.to_string(),
                            lx,
                            ly,
                        },
                    ));
                }
            }
        }
        best.map(|(_, info)| info)
    }

    pub(super) fn expandPart(
        &mut self,
        partId: &str,
        expand: bool,
    ) -> Result<WoundCompositeResponse, ApiError> {
        let layout = WOUND_LAYOUT
            .iter()
            .find(|p| p.id == partId)
            .ok_or_else(|| ApiError {
                code: "invalid_part".into(),
                message: format!("unknown wound partId: {}", partId),
            })?;
        let (Some(expW), Some(expH)) = (layout.expandW, layout.expandH) else {
            return Err(ApiError {
                code: "not_expandable".into(),
                message: format!("wound part '{}' does not support expansion", partId),
            });
        };
        self.finalizeStroke();
        let (targetW, targetH) = if expand {
            (expW, expH)
        } else {
            (layout.baseW, layout.baseH)
        };

        let mut beforeBuffers = BTreeMap::new();
        let mut afterBuffers = BTreeMap::new();
        let beforeDirty = self.dirtyFiles.clone();
        let beforeSeq = self.currentSeq;
        let mut changedKeys = BTreeSet::new();

        for key in [layout.midName.to_string(), layout.outName.to_string()] {
            let Some(cur) = self.buffers.get(&key).cloned() else {
                continue;
            };
            if cur.width == targetW && cur.height == targetH {
                continue;
            }
            let ox = (targetW as i32 - cur.width as i32) / 2;
            let oy = (targetH as i32 - cur.height as i32) / 2;
            let next = WoundBuffer {
                width: targetW,
                height: targetH,
                pixels: imageOps::resizeCanvasRgba(
                    &cur.pixels,
                    cur.width,
                    cur.height,
                    targetW,
                    targetH,
                    ox,
                    oy,
                ),
            };
            beforeBuffers.insert(key.clone(), Some(cur));
            afterBuffers.insert(key.clone(), Some(next.clone()));
            self.buffers.insert(key.clone(), next);
            self.dirtyFiles.insert(key.clone());
            changedKeys.insert(key);
        }

        self.commitSnapshotIfChanged(beforeSeq, beforeDirty, beforeBuffers, afterBuffers, &changedKeys);
        Ok(self.buildPatchResponse(&changedKeys, None))
    }

    pub(super) fn generateOutline(
        &mut self,
        partIds: Option<&[String]>,
        mirror: bool,
    ) -> Result<WoundCompositeResponse, ApiError> {
        let targets: Vec<&WoundPartLayout> = match partIds {
            Some(ids) if !ids.is_empty() => {
                let mut list = Vec::with_capacity(ids.len());
                for id in ids {
                    let layout = WOUND_LAYOUT
                        .iter()
                        .find(|p| p.id == id.as_str())
                        .ok_or_else(|| ApiError {
                            code: "invalid_part".into(),
                            message: format!("unknown wound partId: {}", id),
                        })?;
                    list.push(layout);
                }
                list
            }
            _ => WOUND_LAYOUT.iter().collect(),
        };

        self.finalizeStroke();
        let beforeDirty = self.dirtyFiles.clone();
        let beforeSeq = self.currentSeq;
        let mut beforeBuffers = BTreeMap::new();
        let mut afterBuffers = BTreeMap::new();
        let mut changedKeys = BTreeSet::new();

        for layout in targets {
            self.applyOutlineForPair(
                layout.midName,
                layout.outName,
                &mut beforeBuffers,
                &mut afterBuffers,
                &mut changedKeys,
            );
            if layout.paired && !mirror {
                let midR = format!("{}R", layout.midName);
                let outR = format!("{}R", layout.outName);
                if self.buffers.contains_key(&midR) {
                    self.applyOutlineForPair(&midR, &outR, &mut beforeBuffers, &mut afterBuffers, &mut changedKeys);
                } else if self.buffers.contains_key(&outR) {
                    self.applyOutlineForPair(layout.midName, &outR, &mut beforeBuffers, &mut afterBuffers, &mut changedKeys);
                }
            }
        }

        self.commitSnapshotIfChanged(beforeSeq, beforeDirty, beforeBuffers, afterBuffers, &changedKeys);
        Ok(self.buildPatchResponse(&changedKeys, None))
    }

    fn commitSnapshotIfChanged(
        &mut self,
        beforeSeq: u64,
        beforeDirty: BTreeSet<String>,
        beforeBuffers: BTreeMap<String, Option<WoundBuffer>>,
        afterBuffers: BTreeMap<String, Option<WoundBuffer>>,
        changedKeys: &BTreeSet<String>,
    ) {
        if changedKeys.is_empty() {
            return;
        }
        self.nextSeq = self.nextSeq.saturating_add(1);
        self.currentSeq = self.nextSeq;
        self.pushUndoStep(UndoStep {
            beforeSeq,
            afterSeq: self.currentSeq,
            beforeBuffers,
            afterBuffers,
            beforeDirty,
            afterDirty: self.dirtyFiles.clone(),
        });
    }

    fn applyOutlineForPair(
        &mut self,
        midKey: &str,
        outKey: &str,
        beforeBuffers: &mut BTreeMap<String, Option<WoundBuffer>>,
        afterBuffers: &mut BTreeMap<String, Option<WoundBuffer>>,
        changedKeys: &mut BTreeSet<String>,
    ) {
        let Some(midBuf) = self.buffers.get(midKey) else {
            return;
        };
        let solid: Vec<bool> = midBuf.pixels.chunks_exact(4).map(|px| px[3] >= 120).collect();
        let next = WoundBuffer {
            width: midBuf.width,
            height: midBuf.height,
            pixels: woundBody::buildOutlineFromSolidMask(&solid, midBuf.width, midBuf.height),
        };
        let prev = self.buffers.get(outKey).cloned();
        if prev.as_ref() == Some(&next) {
            return;
        }
        beforeBuffers.entry(outKey.to_string()).or_insert(prev);
        afterBuffers.insert(outKey.to_string(), Some(next.clone()));
        self.buffers.insert(outKey.to_string(), next);
        self.dirtyFiles.insert(outKey.to_string());
        changedKeys.insert(outKey.to_string());
    }

    pub(super) fn undo(&mut self) -> WoundCompositeResponse {
        self.finalizeStroke();
        let Some(step) = self.undoStack.pop_back() else {
            return self.buildPatchResponse(&BTreeSet::new(), None);
        };
        let changedKeys = self.restoreSnapshotMap(&step.beforeBuffers, step.beforeSeq, &step.beforeDirty);
        self.redoStack.push(step);
        self.buildPatchResponse(&changedKeys, None)
    }

    pub(super) fn redo(&mut self) -> WoundCompositeResponse {
        self.finalizeStroke();
        let Some(step) = self.redoStack.pop() else {
            return self.buildPatchResponse(&BTreeSet::new(), None);
        };
        let changedKeys = self.restoreSnapshotMap(&step.afterBuffers, step.afterSeq, &step.afterDirty);
        self.undoStack.push_back(step);
        self.buildPatchResponse(&changedKeys, None)
    }

    fn restoreSnapshotMap(
        &mut self,
        map: &BTreeMap<String, Option<WoundBuffer>>,
        targetSeq: u64,
        snapshotDirty: &BTreeSet<String>,
    ) -> BTreeSet<String> {
        let mut changedKeys = BTreeSet::new();
        for (k, val) in map {
            match val {
                Some(buf) => {
                    self.buffers.insert(k.clone(), buf.clone());
                }
                None => {
                    self.buffers.remove(k);
                }
            }
            changedKeys.insert(k.clone());
        }
        self.currentSeq = targetSeq;
        if self.currentSeq == self.savedSeq {
            self.dirtyFiles.clear();
        } else if self.savedSeq == 0 {
            self.dirtyFiles = snapshotDirty.clone();
        } else {
            self.dirtyFiles.extend(map.keys().cloned());
        }
        changedKeys
    }

    pub(super) fn buildFullResponse(&self) -> WoundCompositeResponse {
        let buffers = self.buffers.iter().map(|(k, b)| encodePatch(k, b)).collect();
        self.assembleResponse(buffers, None)
    }

    fn buildPatchResponse(
        &self,
        changedKeys: &BTreeSet<String>,
        hit: Option<(String, u32, u32)>,
    ) -> WoundCompositeResponse {
        let mut buffers = Vec::with_capacity(changedKeys.len());
        for k in changedKeys {
            match self.buffers.get(k) {
                Some(b) => buffers.push(encodePatch(k, b)),
                // 撤销删除新建的 `*R` 拆件时返回空尺寸补丁，通知前端移出本地缓冲。
                None => buffers.push(WoundBufferPatch {
                    key: k.clone(),
                    width: 0,
                    height: 0,
                    rgbaB64: String::new(),
                    colored: false,
                }),
            }
        }
        self.assembleResponse(buffers, hit)
    }

    fn assembleResponse(
        &self,
        buffers: Vec<WoundBufferPatch>,
        hit: Option<(String, u32, u32)>,
    ) -> WoundCompositeResponse {
        let parts = WOUND_LAYOUT
            .iter()
            .map(|layout| {
                let (w, h) = self
                    .buffers
                    .get(layout.midName)
                    .map(|b| (b.width, b.height))
                    .unwrap_or((layout.baseW, layout.baseH));
                WoundPartState {
                    id: layout.id.to_string(),
                    midName: layout.midName.to_string(),
                    outName: layout.outName.to_string(),
                    width: w,
                    height: h,
                    baseW: layout.baseW,
                    baseH: layout.baseH,
                    expandW: layout.expandW,
                    expandH: layout.expandH,
                    expanded: layout.expandW.is_some() && (w > layout.baseW || h > layout.baseH),
                    cx: layout.cx,
                    cy: layout.cy,
                    paired: layout.paired,
                    zOrder: layout.zOrder,
                    colored: self.isPartColored(layout),
                }
            })
            .collect();
        let (hitPart, hitLocalX, hitLocalY) = match hit {
            Some((p, x, y)) => (Some(p), Some(x), Some(y)),
            None => (None, None, None),
        };
        WoundCompositeResponse {
            sessionKey: self.sessionKey.clone(),
            canvasWidth: COMP_W,
            canvasHeight: COMP_H,
            centerX: COMP_CX,
            centerY: COMP_CY,
            parts,
            buffers,
            dirtyFiles: self.dirtyFiles.iter().cloned().collect(),
            canUndo: !self.undoStack.is_empty(),
            canRedo: !self.redoStack.is_empty(),
            hitPart,
            hitLocalX,
            hitLocalY,
        }
    }

    fn isPartColored(&self, layout: &WoundPartLayout) -> bool {
        let mut keys = vec![layout.midName.to_string(), layout.outName.to_string()];
        if layout.paired {
            keys.push(format!("{}R", layout.midName));
            keys.push(format!("{}R", layout.outName));
        }
        keys.iter()
            .any(|k| self.buffers.get(k).is_some_and(|b| hasColoredPixels(&b.pixels)))
    }
}
