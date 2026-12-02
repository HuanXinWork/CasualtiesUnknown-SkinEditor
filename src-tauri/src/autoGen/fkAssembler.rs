// 6 套官方姿态 2D FK 角色组装引擎（1:1 对齐 SkinSync `SkinCharacterAssembler`）。

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::accessories::{self, AccessoryEntry};
use crate::baseSizes::{self, BaseSizes};
use crate::imageOps;

use super::palette::roundToInt;
use super::woundBody::loadWingsMap;

const LOGICAL_CANVAS_W: u32 = 148;
const LOGICAL_CANVAS_H: u32 = 148;
const SPECIES_PREFIXES: [&str; 3] = ["experiment", "milky", "dune"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FkPoseKind {
    MenuExperiment = 0,
    MenuMilky = 1,
    MenuDune = 2,
    SelectExperiment = 3,
    SelectMilky = 4,
    SelectDune = 5,
}

#[derive(Debug, Clone)]
pub struct AssembledBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub minX: u32,
    pub minY: u32,
    pub maxX: u32,
    pub maxY: u32,
    pub hasPixels: bool,
}

impl AssembledBuffer {
    fn empty() -> Self {
        Self { width: 0, height: 0, rgba: Vec::new(), minX: 0, minY: 0, maxX: 0, maxY: 0, hasPixels: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartCat {
    Body,
    Head,
    Wings,
    Accessories,
}

impl PartCat {
    fn dirName(self) -> &'static str {
        match self {
            PartCat::Body => "Body",
            PartCat::Head => "Head",
            PartCat::Wings => "Wings",
            PartCat::Accessories => "Accessories",
        }
    }
}

#[derive(Debug, Clone)]
struct AssemblyEntry {
    partName: String,
    cat: PartCat,
    x: i32,
    y: i32,
    rotation: f32,
    zOrder: i32,
    flipX: bool,
}

#[derive(Debug, Clone, Copy)]
struct FkPoseSpec {
    hip: (f32, f32),
    torso: [f32; 4], // downTorso, upTorso, head, tail
    legF: [f32; 3],  // thigh, crus, foot
    legB: [f32; 3],
    armF: [f32; 3],  // upArm, downArm, hand
    armB: [f32; 3],
    wingRotOffset: f32,
    flipWhole: bool,
}

#[derive(Debug, Clone, Copy)]
struct WingAnchor {
    rootX: i32,
    rootY: i32,
    rootRot: f32,
    halfH: f32,
}

struct CachedPixels {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

struct PartLoader<'a> {
    skinDir: &'a Path,
    baseSizes: BaseSizes,
    raw: HashMap<String, Option<CachedPixels>>,
    norm: HashMap<String, Option<CachedPixels>>,
}

impl<'a> PartLoader<'a> {
    fn new(skinDir: &'a Path) -> Self {
        Self {
            skinDir,
            baseSizes: baseSizes::load(skinDir),
            raw: HashMap::new(),
            norm: HashMap::new(),
        }
    }

    fn lookupBaseSize(&self, catDir: &str, partName: &str) -> Option<(u32, u32)> {
        self.baseSizes
            .get(&format!("{}/{}", catDir, partName))
            .or_else(|| self.baseSizes.get(partName))
    }

    fn detectHdSkin(&mut self) -> bool {
        if self.baseSizes.isEmpty() {
            return false;
        }
        let headName = if self.skinDir.join("Head").join("experimentHeadBack.png").is_file() {
            "experimentHeadBack"
        } else if self.skinDir.join("Head").join("experimentHead.png").is_file() {
            "experimentHead"
        } else {
            return false;
        };
        let Some((bsW, _)) = self.lookupBaseSize("Head", headName).filter(|(w, _)| *w > 0) else {
            return false;
        };
        let Some(raw) = self.loadRaw("Head", headName) else {
            return false;
        };
        raw.w >= roundToInt(bsW as f32 * 1.5).max(1) as u32
    }

    fn loadRaw(&mut self, catDir: &str, partName: &str) -> Option<&CachedPixels> {
        let key = format!("{}/{}", catDir, partName);
        if !self.raw.contains_key(&key) {
            let fullPath = self.skinDir.join(catDir).join(format!("{}.png", partName));
            let loaded = imageOps::loadPng(&fullPath)
                .ok()
                .filter(|(w, h, _)| *w > 0 && *h > 0)
                .map(|(w, h, rgba)| CachedPixels { w, h, rgba });
            self.raw.insert(key.clone(), loaded);
        }
        self.raw.get(&key).and_then(|o| o.as_ref())
    }

    fn loadNormalized(&mut self, catDir: &str, partName: &str, canvasScale: u32) -> Option<&CachedPixels> {
        let key = format!("{}/{}@{}", catDir, partName, canvasScale);
        if !self.norm.contains_key(&key) {
            let bs = self.lookupBaseSize(catDir, partName);
            let normalized = self.loadRaw(catDir, partName).map(|raw| {
                let (tw, th) = match bs {
                    Some((bw, bh)) if bw > 0 && bh > 0 => (bw * canvasScale, bh * canvasScale),
                    _ => (raw.w * canvasScale, raw.h * canvasScale),
                };
                if raw.w == tw && raw.h == th {
                    CachedPixels { w: raw.w, h: raw.h, rgba: raw.rgba.clone() }
                } else {
                    CachedPixels { w: tw, h: th, rgba: imageOps::scaleNearest(&raw.rgba, raw.w, raw.h, tw, th) }
                }
            });
            self.norm.insert(key.clone(), normalized);
        }
        self.norm.get(&key).and_then(|o| o.as_ref())
    }
}

fn defaultAssembly() -> Vec<AssemblyEntry> {
    let slot = |name: &str, cat: PartCat, x: i32, y: i32, rot: f32, z: i32| AssemblyEntry {
        partName: name.to_string(), cat, x, y, rotation: rot, zOrder: z, flipX: false,
    };
    vec![
        slot("experimentUpArm", PartCat::Body, 1, -11, 276.0, -50),
        slot("experimentDownArm", PartCat::Body, -2, -5, 2.0, -60),
        slot("experimentHandB", PartCat::Body, -1, 2, 28.0, -40),
        slot("experimentThigh", PartCat::Body, -3, 2, 322.0, -10),
        slot("experimentCrus", PartCat::Body, -9, 6, 281.0, -20),
        slot("experimentFoot", PartCat::Body, -14, 10, 337.0, -30),
        slot("experimentDownTorso", PartCat::Body, 1, -3, 331.0, 10),
        slot("experimentUpTorso", PartCat::Body, 6, -10, 322.0, 20),
        slot("experimentTail", PartCat::Body, 0, 3, 1.0, 0),
        slot("experimentThigh", PartCat::Body, 2, 1, 55.0, 100),
        slot("experimentCrus", PartCat::Body, 3, 5, 316.0, 90),
        slot("experimentFoot", PartCat::Body, 1, 12, 16.0, 80),
        slot("experimentUpArm", PartCat::Body, 3, -8, 324.0, 150),
        slot("experimentDownArm", PartCat::Body, 6, -1, 58.0, 160),
        slot("experimentHandF", PartCat::Body, 12, 2, 70.0, 170),
        slot("wingUL", PartCat::Wings, -2, -8, 314.0, 5),
        slot("wingDL", PartCat::Wings, -1, -10, 0.0, 4),
        slot("wingUR", PartCat::Wings, -2, -9, 318.0, 5),
        slot("wingDR", PartCat::Wings, 0, -12, 0.0, 4),
        slot("experimentHeadBack", PartCat::Head, 10, -19, 347.0, 50),
        slot("experimentEyeOpen", PartCat::Head, 10, -19, 347.0, 53),
    ]
}

fn accessoryParentIdx(limb: &str) -> Option<usize> {
    match limb {
        "Head" => Some(20),
        "UpTorso" => Some(7),
        "DownTorso" => Some(6),
        "Tail" => Some(8),
        "UpArmF" | "UpArm" => Some(12),
        "DownArmF" | "DownArm" => Some(13),
        "HandF" | "Hand" => Some(14),
        "ThighF" | "Thigh" => Some(9),
        "CrusF" | "Crus" => Some(10),
        "FootF" | "Foot" => Some(11),
        "UpArmB" => Some(0),
        "DownArmB" => Some(1),
        "HandB" => Some(2),
        "ThighB" => Some(3),
        "CrusB" => Some(4),
        "FootB" => Some(5),
        _ => None,
    }
}

fn getPoseSpec(pose: FkPoseKind) -> FkPoseSpec {
    match pose {
        FkPoseKind::MenuMilky => FkPoseSpec {
            hip: (-3.0, 5.0), torso: [-2.0, -6.0, -22.0, -28.0],
            legF: [96.0, -16.0, 58.0], legB: [88.0, -20.0, 54.0],
            armF: [-16.0, 88.0, 96.0], armB: [8.0, 96.0, 102.0],
            wingRotOffset: 18.0, flipWhole: false,
        },
        FkPoseKind::MenuDune => FkPoseSpec {
            hip: (-2.0, 6.0), torso: [-16.0, -20.0, -4.0, 10.0],
            legF: [108.0, -22.0, 26.0], legB: [92.0, -30.0, 20.0],
            armF: [10.0, 122.0, 130.0], armB: [22.0, 128.0, 134.0],
            wingRotOffset: 10.0, flipWhole: false,
        },
        FkPoseKind::SelectExperiment => FkPoseSpec {
            hip: (0.0, -2.0), torso: [-16.0, -24.0, -10.0, 12.0],
            legF: [42.0, -32.0, 14.0], legB: [-22.0, -58.0, -6.0],
            armF: [-4.0, 76.0, 80.0], armB: [22.0, 90.0, 92.0],
            wingRotOffset: 0.0, flipWhole: true,
        },
        FkPoseKind::SelectMilky => FkPoseSpec {
            hip: (0.0, -3.0), torso: [-6.0, -10.0, -4.0, -32.0],
            legF: [28.0, -24.0, 12.0], legB: [-12.0, -44.0, 2.0],
            armF: [4.0, 114.0, 122.0], armB: [-20.0, 46.0, 56.0],
            wingRotOffset: 16.0, flipWhole: false,
        },
        FkPoseKind::SelectDune => FkPoseSpec {
            hip: (0.0, -4.0), torso: [-16.0, -22.0, 4.0, 6.0],
            legF: [48.0, -26.0, 14.0], legB: [-30.0, -64.0, -8.0],
            armF: [-16.0, 18.0, 10.0], armB: [10.0, 36.0, 24.0],
            wingRotOffset: -4.0, flipWhole: false,
        },
        FkPoseKind::MenuExperiment => FkPoseSpec {
            hip: (-3.0, 6.0), torso: [-8.0, -14.0, 20.0, 4.0],
            legF: [126.0, -18.0, 58.0], legB: [116.0, -22.0, 54.0],
            armF: [-18.0, 54.0, 42.0], armB: [-2.0, 68.0, 56.0],
            wingRotOffset: 14.0, flipWhole: false,
        },
    }
}

fn localToWorld(rotDeg: f32, lx: f32, ly: f32) -> (f32, f32) {
    let rad = -rotDeg.to_radians();
    let (c, s) = (rad.cos(), rad.sin());
    (lx * c - ly * s, lx * s + ly * c)
}

fn placeSegment(joint: (f32, f32), rot: f32, px: f32, py: f32, dx: f32, dy: f32) -> ((f32, f32), (f32, f32)) {
    let p = localToWorld(rot, px, py);
    let center = (joint.0 - p.0, joint.1 - p.1);
    let d = localToWorld(rot, dx, dy);
    (center, (center.0 + d.0, center.1 + d.1))
}

fn placeEnd(joint: (f32, f32), rot: f32, px: f32, py: f32) -> (f32, f32) {
    let p = localToWorld(rot, px, py);
    (joint.0 - p.0, joint.1 - p.1)
}

fn offsetBy(base: (f32, f32), rot: f32, lx: f32, ly: f32) -> (f32, f32) {
    let d = localToWorld(rot, lx, ly);
    (base.0 + d.0, base.1 + d.1)
}

fn applyPose(entry: &mut AssemblyEntry, pos: (f32, f32), rot: f32) {
    entry.x = roundToInt(pos.0);
    entry.y = roundToInt(pos.1);
    let r = rot % 360.0;
    entry.rotation = if r < 0.0 { r + 360.0 } else { r };
}

fn buildPoseEntries(pose: FkPoseKind, eyePartName: &str) -> (Vec<AssemblyEntry>, f32, bool) {
    let mut arr = defaultAssembly();
    arr[20].partName = if eyePartName.is_empty() { "experimentEyeOpen" } else { eyePartName }.to_string();

    let s = getPoseSpec(pose);
    let [dtRot, utRot, headRot, tailRot] = s.torso;
    let dt = s.hip;
    let waist = offsetBy(dt, dtRot, 0.0, -4.6);
    let (ut, neck) = placeSegment(waist, utRot, -1.5, 5.2, -1.2, -4.2);
    let head = placeEnd(neck, headRot, -1.2, 4.6);
    let tail = offsetBy(dt, dtRot, -2.6, 3.6);

    let (thighF, kneeF) = placeSegment(offsetBy(dt, dtRot, 0.8, 2.2), s.legF[0], 0.0, -4.8, 0.4, 3.2);
    let (crusF, ankleF) = placeSegment(kneeF, s.legF[1], -1.0, -3.5, -0.6, 2.4);
    let footF = placeEnd(ankleF, s.legF[2], 0.4, -4.4);

    let (thighB, kneeB) = placeSegment(offsetBy(dt, dtRot, -1.4, 2.2), s.legB[0], 0.0, -4.8, 0.4, 3.2);
    let (crusB, ankleB) = placeSegment(kneeB, s.legB[1], -1.0, -3.5, -0.6, 2.4);
    let footB = placeEnd(ankleB, s.legB[2], 0.4, -4.4);

    let (upArmF, elbowF) = placeSegment(offsetBy(ut, utRot, -1.2, -2.4), s.armF[0], -0.5, -3.6, -0.5, 3.6);
    let (dnArmF, wristF) = placeSegment(elbowF, s.armF[1], -0.8, -5.2, -0.5, 3.6);
    let handF = placeEnd(wristF, s.armF[2], -0.6, -3.4);

    let (upArmB, elbowB) = placeSegment(offsetBy(ut, utRot, 0.8, -2.6), s.armB[0], -0.5, -3.6, -0.5, 3.6);
    let (dnArmB, wristB) = placeSegment(elbowB, s.armB[1], -0.8, -5.2, -0.5, 3.6);
    let handB = placeEnd(wristB, s.armB[2], -0.4, -3.4);

    let poses: [(usize, (f32, f32), f32); 17] = [
        (0, upArmB, s.armB[0]), (1, dnArmB, s.armB[1]), (2, handB, s.armB[2]),
        (3, thighB, s.legB[0]), (4, crusB, s.legB[1]), (5, footB, s.legB[2]),
        (6, dt, dtRot), (7, ut, utRot), (8, tail, tailRot),
        (9, thighF, s.legF[0]), (10, crusF, s.legF[1]), (11, footF, s.legF[2]),
        (12, upArmF, s.armF[0]), (13, dnArmF, s.armF[1]), (14, handF, s.armF[2]),
        (19, head, headRot), (20, head, headRot),
    ];
    for (idx, pos, rot) in poses {
        applyPose(&mut arr[idx], pos, rot);
    }

    (arr, s.wingRotOffset, s.flipWhole)
}

/// 按姿态、物种（0=Experiment, 1=Milky, 2=Dune）与眼部词元组装角色 RGBA8（左上原点）。
pub fn assembleCharacter(
    skinDir: &Path,
    charType: usize,
    pose: FkPoseKind,
    eyeLemma: &str,
) -> AssembledBuffer {
    if !skinDir.is_dir() {
        return AssembledBuffer::empty();
    }

    let ct = charType.min(2);
    let mut loader = PartLoader::new(skinDir);
    let canvasScale: u32 = if loader.detectHdSkin() { 2 } else { 1 };
    let cw = LOGICAL_CANVAS_W * canvasScale;
    let ch = LOGICAL_CANVAS_H * canvasScale;
    let mut canvas = vec![0u8; (cw * ch * 4) as usize];

    let eyeFull = format!("experiment{}", if eyeLemma.is_empty() { "EyeOpen" } else { eyeLemma });
    let (poseEntries, wingRotOffset, flipWhole) = buildPoseEntries(pose, &eyeFull);
    let defaults = defaultAssembly();
    let torsoDx = poseEntries[7].x - defaults[7].x;
    let torsoDy = poseEntries[7].y - defaults[7].y;

    let wings = loadWingsMap(skinDir);
    let mut entries = poseEntries.clone();
    let accById = appendAccessoryEntries(skinDir, &poseEntries, &mut entries);

    for e in &mut entries {
        if e.cat != PartCat::Wings {
            continue;
        }
        let Some(wp) = wings.get(&e.partName) else {
            continue;
        };
        let isUpper = e.partName == "wingUL" || e.partName == "wingUR";
        e.x = if isUpper { wp.x + torsoDx } else { wp.x };
        e.y = if isUpper { wp.y + torsoDy } else { wp.y };
        e.rotation = if isUpper { wp.rotation + wingRotOffset } else { wp.rotation };
        e.zOrder = wp.zOrder;
    }

    let mut upL: Option<WingAnchor> = None;
    let mut upR: Option<WingAnchor> = None;
    for e in &entries {
        if e.cat != PartCat::Wings || (e.partName != "wingUL" && e.partName != "wingUR") {
            continue;
        }
        let Some(px) = loader.loadNormalized("Wings", &e.partName, canvasScale) else {
            continue;
        };
        let anchor = WingAnchor {
            rootX: e.x, rootY: e.y, rootRot: e.rotation,
            halfH: (px.h as f32 / canvasScale as f32) * 0.5,
        };
        if e.partName == "wingUL" { upL = Some(anchor); } else { upR = Some(anchor); }
    }

    entries.sort_by_key(|e| e.zOrder);

    for entry in &entries {
        if entry.cat == PartCat::Accessories {
            drawAccessory(&mut canvas, cw, ch, canvasScale, entry, &poseEntries, &accById, &mut loader);
            continue;
        }

        let (mut effX, mut effY, mut effRot) = (entry.x, entry.y, entry.rotation);
        if entry.cat == PartCat::Wings && (entry.partName == "wingDL" || entry.partName == "wingDR") {
            if let Some(a) = if entry.partName == "wingDL" { upL } else { upR } {
                let (lx, ly) = (entry.x as f32, a.halfH + entry.y as f32);
                let (dx, dy) = localToWorld(a.rootRot, lx, ly);
                effX = a.rootX + roundToInt(dx);
                effY = a.rootY + roundToInt(dy);
                effRot = a.rootRot + entry.rotation;
            }
        }

        let side = if entry.zOrder >= 0 { 'F' } else { 'B' };
        let catDir = entry.cat.dirName();
        let Some(resolved) = resolveSpeciesAwarePartName(skinDir, catDir, &entry.partName, ct, side) else {
            continue;
        };
        let Some(pix) = loader.loadNormalized(catDir, &resolved, canvasScale) else {
            continue;
        };
        let cx = (cw / 2) as i32 + effX * canvasScale as i32;
        let cy = (ch / 2) as i32 + effY * canvasScale as i32;
        imageOps::blitWithRotation(&mut canvas, cw, ch, &pix.rgba, pix.w, pix.h, cx, cy, effRot, entry.flipX);
    }

    if flipWhole {
        flipHorizontal(&mut canvas, cw, ch);
    }

    let mut result = AssembledBuffer {
        width: cw, height: ch, rgba: canvas,
        minX: 0, minY: 0, maxX: 0, maxY: 0, hasPixels: false,
    };
    computeOpaqueBounds(&mut result);
    result
}

fn appendAccessoryEntries(
    skinDir: &Path,
    poseEntries: &[AssemblyEntry],
    entries: &mut Vec<AssemblyEntry>,
) -> HashMap<String, AccessoryEntry> {
    let mut accById = HashMap::new();
    for acc in accessories::loadAccessories(&skinDir.join("accessories.json")) {
        if !acc.enabled || acc.id.is_empty() {
            continue;
        }
        if let Some(pIdx) = accessoryParentIdx(&acc.limb) {
            let p = &poseEntries[pIdx];
            entries.push(AssemblyEntry {
                partName: format!("__acc:{}", acc.id),
                cat: PartCat::Accessories,
                x: p.x, y: p.y, rotation: p.rotation + acc.rot, zOrder: p.zOrder + acc.z, flipX: p.flipX,
            });
        }
        if let Some(ref secs) = acc.secondaryLimbs {
            for (idx, sec) in secs.iter().enumerate() {
                let Some(sIdx) = accessoryParentIdx(&sec.limb) else {
                    continue;
                };
                let sp = &poseEntries[sIdx];
                entries.push(AssemblyEntry {
                    partName: format!("__acc:{}#{}", acc.id, idx),
                    cat: PartCat::Accessories,
                    x: sp.x, y: sp.y, rotation: sp.rotation + sec.rot, zOrder: sp.zOrder + sec.z, flipX: sp.flipX,
                });
            }
        }
        accById.insert(acc.id.clone(), acc);
    }
    accById
}

#[allow(clippy::too_many_arguments)]
fn drawAccessory(
    canvas: &mut [u8],
    cw: u32,
    ch: u32,
    canvasScale: u32,
    entry: &AssemblyEntry,
    poseEntries: &[AssemblyEntry],
    accById: &HashMap<String, AccessoryEntry>,
    loader: &mut PartLoader<'_>,
) {
    let Some(raw) = entry.partName.strip_prefix("__acc:") else {
        return;
    };
    let mut target: Option<(&AccessoryEntry, Option<usize>)> = None;
    if let Some(hashPos) = raw.rfind('#').filter(|&p| p > 0) {
        if let Ok(parsedIdx) = raw[hashPos + 1..].parse::<usize>() {
            if let Some(acc) = accById.get(&raw[..hashPos]) {
                if acc.secondaryLimbs.as_ref().map(|v| parsedIdx < v.len()).unwrap_or(false) {
                    target = Some((acc, Some(parsedIdx)));
                }
            }
        }
    }
    if target.is_none() {
        target = accById.get(raw).map(|a| (a, None));
    }
    let Some((acc, secIdx)) = target else {
        return;
    };

    let (sprite, offX, offY, limb) = match secIdx {
        Some(idx) => {
            let sec = &acc.secondaryLimbs.as_ref().unwrap()[idx];
            (sec.sprite.as_str(), sec.offX, sec.offY, sec.limb.as_str())
        }
        None => (acc.sprite.as_str(), acc.offX, acc.offY, acc.limb.as_str()),
    };
    if sprite.is_empty() {
        return;
    }
    let parentRot = accessoryParentIdx(limb)
        .and_then(|i| poseEntries.get(i))
        .map(|e| e.rotation)
        .unwrap_or(entry.rotation);

    let Some(pix) = loader.loadNormalized("Accessories", sprite, canvasScale) else {
        return;
    };
    let (dx, dy) = localToWorld(parentRot, offX as f32, offY as f32);
    let cx = (cw / 2) as i32 + roundToInt((entry.x as f32 + dx) * canvasScale as f32);
    let cy = (ch / 2) as i32 + roundToInt((entry.y as f32 + dy) * canvasScale as f32);
    imageOps::blitWithRotation(canvas, cw, ch, &pix.rgba, pix.w, pix.h, cx, cy, entry.rotation, entry.flipX);
}

fn resolveSpeciesAwarePartName(
    skinDir: &Path,
    catDir: &str,
    defaultName: &str,
    charType: usize,
    side: char,
) -> Option<String> {
    let dir = skinDir.join(catDir);
    if !dir.is_dir() {
        return None;
    }

    let lemma = defaultName.strip_prefix("experiment").unwrap_or(defaultName);
    let pref = SPECIES_PREFIXES[charType.min(2)];
    let mut candidates: Vec<String> = Vec::with_capacity(12);

    addSidedAndPlain(&mut candidates, &format!("{}{}", pref, lemma), lemma, side);
    if charType == 1 {
        if lemma == "UpTorso" {
            addSidedAndPlain(&mut candidates, "milkytorso", lemma, side);
        } else if lemma == "DownArm" {
            addSidedAndPlain(&mut candidates, "mildownarm", lemma, side);
        }
    }
    if charType != 0 {
        addSidedAndPlain(&mut candidates, &format!("experiment{}", lemma), lemma, side);
    }
    if lemma == "UpTorso" {
        addSidedAndPlain(&mut candidates, "experimenttorso", lemma, side);
        if charType != 1 {
            addSidedAndPlain(&mut candidates, "milkytorso", lemma, side);
        }
    } else if lemma == "DownArm" && charType != 1 {
        addSidedAndPlain(&mut candidates, "mildownarm", lemma, side);
    }
    addSidedAndPlain(&mut candidates, lemma, lemma, side);

    if lemma == "HandF" {
        candidates.push(format!("{}Hand", pref));
        candidates.push("experimentHand".to_string());
        candidates.push("duneHand".to_string());
        candidates.push("Hand".to_string());
    } else if lemma == "HandB" {
        candidates.push(format!("{}HandAlt", pref));
        candidates.push(format!("{}Hand", pref));
        candidates.push("experimentHandAlt".to_string());
        candidates.push("experimentHand".to_string());
        candidates.push("duneHandAlt".to_string());
        candidates.push("duneHand".to_string());
        candidates.push("HandAlt".to_string());
        candidates.push("Hand".to_string());
    }

    if lemma == "EyeClosed" {
        candidates.push(format!("{}EyesClosed", pref));
        candidates.push("experimentEyesClosed".to_string());
    } else if lemma == "EyeHalfClosed" {
        candidates.push(format!("{}EyesHalfClosed", pref));
        candidates.push("experimentEyesHalfClosed".to_string());
    }

    if lemma.starts_with("Eye") && lemma != "EyeOpen" {
        candidates.push(format!("{}EyeOpen", pref));
        candidates.push("experimentEyeOpen".to_string());
        candidates.push("EyeOpen".to_string());
    } else if lemma == "HeadBack" {
        candidates.push(format!("{}Head", pref));
        candidates.push("experimentHead".to_string());
        candidates.push("Head".to_string());
    }

    for name in &candidates {
        if dir.join(format!("{}.png", name)).is_file() {
            return Some(name.clone());
        }
    }

    // 兼容大小写敏感文件系统：若直接探测未命中，再做目录内大小写无关匹配。
    let existing: Vec<String> = fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_file() { return None; }
            let lower = p.file_name()?.to_str()?.to_ascii_lowercase();
            if !lower.ends_with(".png") || lower.ends_with(".zones.png") { return None; }
            Some(p.file_stem()?.to_str()?.to_string())
        })
        .collect();
    candidates.iter().find_map(|c| existing.iter().find(|s| s.eq_ignore_ascii_case(c)).cloned())
}

fn addSidedAndPlain(list: &mut Vec<String>, baseName: &str, lemma: &str, side: char) {
    if matches!(lemma, "UpArm" | "DownArm" | "Thigh" | "Crus" | "Foot") && (side == 'F' || side == 'B') {
        list.push(format!("{}{}", baseName, side));
    }
    if side == 'B' && matches!(lemma, "UpArm" | "DownArm" | "Thigh") {
        list.push(format!("{}Alt", baseName));
    }
    list.push(baseName.to_string());
}

fn flipHorizontal(rgba: &mut [u8], w: u32, h: u32) {
    let (wi, hi) = (w as usize, h as usize);
    for y in 0..hi {
        let row = y * wi;
        for x in 0..(wi / 2) {
            let (a, b) = ((row + x) * 4, (row + (wi - 1 - x)) * 4);
            for k in 0..4 {
                rgba.swap(a + k, b + k);
            }
        }
    }
}

fn computeOpaqueBounds(buf: &mut AssembledBuffer) {
    let (wi, hi) = (buf.width as usize, buf.height as usize);
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for y in 0..hi {
        let row = y * wi;
        for x in 0..wi {
            if buf.rgba[(row + x) * 4 + 3] >= 24 {
                bounds = Some(match bounds {
                    None => (x, x, y, y),
                    Some((x0, x1, y0, y1)) => (x0.min(x), x1.max(x), y0.min(y), y1.max(y)),
                });
            }
        }
    }
    if let Some((minX, maxX, minY, maxY)) = bounds {
        buf.minX = minX as u32;
        buf.maxX = maxX as u32;
        buf.minY = minY as u32;
        buf.maxY = maxY as u32;
        buf.hasPixels = true;
    }
}
