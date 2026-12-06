// 医疗面板组合直绘会话状态：命中归属、Bresenham 绘制、居中扩边、外框生成与 50 步撤销重做。
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;

use crate::apiLayer::ApiError;
use crate::autoGen::woundBody;
use crate::imageOps;
use crate::woundView::{WoundPartLayout, WOUND_LAYOUT};

use super::{
    blendSoftOver, encodePatch, hasColoredPixels, slotTopLeft, WoundBufferPatch,
    WoundChannel, WoundCompositeResponse, WoundPaintRequest, WoundPartState,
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
pub(super) struct HitInfo {
    pub partId: String,
    pub key: String,
    pub baseKey: String,
    pub lx: u32,
    pub ly: u32,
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

    pub(super) fn hasNoActiveStroke(&self) -> bool {
        self.activeStroke.is_none()
    }

    pub(super) fn applyPaint(&mut self, req: &WoundPaintRequest) -> WoundCompositeResponse {
        super::symmetry::applyPaintWithSymmetry(self, req)
    }

    /// 懒克隆缺失 `*R` 或回退读取基线时，优先读取本笔开始前的 `baseKey` 快照，
    /// 避免同笔先写左肢 `baseKey` 后，右肢再克隆出已被改脏的像素。
    fn resolveFallbackBaseBuffer(&self, baseKey: &str) -> Option<&WoundBuffer> {
        if let Some(Some(orig)) = self
            .activeStroke
            .as_ref()
            .and_then(|s| s.beforeBuffers.get(baseKey))
        {
            return Some(orig);
        }
        self.buffers.get(baseKey)
    }

    /// 命中判定读取整笔开始前的只读基线，避免同一 `activeStroke` 跨批次续笔重送衔接点时
    /// 因前一批已擦除顶层 alpha 而穿透命中小腿等重叠下层拆件。
    fn resolveHitBaselineBuffer(&self, targetKey: &str, baseKey: &str) -> Option<&WoundBuffer> {
        if let Some(entry) = self
            .activeStroke
            .as_ref()
            .and_then(|s| s.beforeBuffers.get(targetKey))
        {
            return match entry {
                Some(orig) => Some(orig),
                None => self.resolveFallbackBaseBuffer(baseKey),
            };
        }
        self.buffers
            .get(targetKey)
            .or_else(|| self.resolveFallbackBaseBuffer(baseKey))
    }

    fn ensureMutableBuffer(&mut self, key: &str, baseKey: &str) -> bool {
        if let Some(stroke) = self.activeStroke.as_mut() {
            stroke
                .beforeBuffers
                .entry(key.to_string())
                .or_insert_with(|| self.buffers.get(key).cloned());
        }
        if !self.buffers.contains_key(key) {
            let Some(cloned) = self.resolveFallbackBaseBuffer(baseKey).cloned() else {
                return false;
            };
            self.buffers.insert(key.to_string(), cloned);
        }
        true
    }

    pub(super) fn writeHardPixel(&mut self, hit: &HitInfo, color: [u8; 4]) -> bool {
        let Some(readBuf) = self
            .buffers
            .get(&hit.key)
            .or_else(|| self.resolveFallbackBaseBuffer(&hit.baseKey))
        else {
            return false;
        };
        if hit.lx >= readBuf.width || hit.ly >= readBuf.height {
            return false;
        }
        let off = ((hit.ly as usize) * (readBuf.width as usize) + (hit.lx as usize)) * 4;
        if readBuf.pixels[off..off + 4] == color {
            return false;
        }
        if !self.ensureMutableBuffer(&hit.key, &hit.baseKey) {
            return false;
        }
        let Some(buf) = self.buffers.get_mut(&hit.key) else {
            return false;
        };
        buf.pixels[off..off + 4].copy_from_slice(&color);
        self.dirtyFiles.insert(hit.key.clone());
        true
    }

    pub(super) fn writeSoftPixel(&mut self, hit: &HitInfo, cov: u8, color: [u8; 4]) -> bool {
        let Some((w, h, curPixel, basePixel)) = self
            .buffers
            .get(&hit.key)
            .or_else(|| self.resolveFallbackBaseBuffer(&hit.baseKey))
            .and_then(|b| {
                if hit.lx >= b.width || hit.ly >= b.height {
                    return None;
                }
                let pi = (hit.ly as usize) * (b.width as usize) + (hit.lx as usize);
                let off = pi * 4;
                let cur = [b.pixels[off], b.pixels[off + 1], b.pixels[off + 2], b.pixels[off + 3]];
                let base = self
                    .activeStroke
                    .as_ref()
                    .and_then(|s| s.softBaselines.get(&hit.key))
                    .map(|buf| [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
                    .unwrap_or(cur);
                Some((b.width, b.height, cur, base))
            })
        else {
            return false;
        };
        let pi = (hit.ly as usize) * (w as usize) + (hit.lx as usize);
        let prevCov = self
            .activeStroke
            .as_ref()
            .and_then(|s| s.softCoverage.get(&hit.key))
            .and_then(|c| c.get(pi).copied())
            .unwrap_or(0);
        if cov <= prevCov {
            return false;
        }
        let blended = blendSoftOver(basePixel, color, cov);
        if curPixel == blended {
            return false;
        }
        if !self.ensureMutableBuffer(&hit.key, &hit.baseKey) {
            return false;
        }
        let total = (w as usize) * (h as usize);
        if let Some(stroke) = self.activeStroke.as_mut() {
            let initialPixels = &self.buffers[&hit.key].pixels;
            stroke
                .softBaselines
                .entry(hit.key.clone())
                .or_insert_with(|| initialPixels.clone());
            let covBuf = stroke
                .softCoverage
                .entry(hit.key.clone())
                .or_insert_with(|| vec![0u8; total]);
            if covBuf.len() < total {
                covBuf.resize(total, 0);
            }
            covBuf[pi] = cov;
        } else {
            return false;
        }
        let buf = self.buffers.get_mut(&hit.key).unwrap();
        let off = pi * 4;
        buf.pixels[off..off + 4].copy_from_slice(&blended);
        self.dirtyFiles.insert(hit.key.clone());
        true
    }

    pub(super) fn applyFloodFill(&mut self, hit: &HitInfo, color: [u8; 4]) -> bool {
        let Some(srcBuf) = self
            .buffers
            .get(&hit.key)
            .or_else(|| self.resolveFallbackBaseBuffer(&hit.baseKey))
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

    pub(super) fn resolveHit(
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
                // 命中判定统一读取整笔开始前快照（缺失 `*R` 回退 `baseKey` 笔前基线）。
                let readBuf = self.resolveHitBaselineBuffer(&targetKey, baseKey)?;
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

    pub(super) fn buildPatchResponse(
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
