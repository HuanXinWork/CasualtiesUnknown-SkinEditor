// 静态角色装配合成与跨角色贴图选取（对齐 SkinSync `SkinPreviewRenderer`）。

use std::collections::HashMap;
use std::path::Path;

use crate::accessories;
use crate::assemblyTable::{
    self, AssemblyEntry, AssemblyPosition, AssemblyVariants, HeadVariant, Orientation,
};
use crate::baseSizes;
use crate::dataPaths;
use crate::imageOps;
use crate::skinLoader::{self, PartCategory};

use super::types::{
    ApiError, AssemblyOverride, CompositeParams, CompositeResult, WingPieceConfig, WingsConfig,
};
use super::zoneRender::{renderZoneEffectsForPart, renderZoneLightsForPart};
use super::{categoryDir, partIdKey, PartSession};

pub(super) const COMPOSITE_W: u32 = 100;
pub(super) const COMPOSITE_H: u32 = 100;

pub(super) struct AccDrawSpec<'a> {
    pub(super) sprite: &'a str,
    pub(super) offX: i32,
    pub(super) offY: i32,
    pub(super) parentRot: f32,
}

pub(super) fn renderComposite(
    params: &CompositeParams,
    wingsConfig: Option<&WingsConfig>,
    overrides: &HashMap<(String, PartCategory), AssemblyOverride>,
    sessions: &HashMap<String, PartSession>,
) -> Result<CompositeResult, ApiError> {
    let skinRoot = dataPaths::resolvePath(&params.skinRoot);
    let skinDir = skinRoot.join(&params.skinName);
    let (table, _source) = assemblyTable::loadAssembly(&skinRoot.join("assembly.json"));
    let baseSizesMap = baseSizes::load(&skinDir);

    let mut entries: Vec<&AssemblyEntry> = table
        .parts
        .iter()
        .filter(|e| {
            variantMatches(
                &e.variants,
                &params.orientation,
                params.expressionIndex,
                &params.headVariant,
            )
        })
        .collect();

    let wingPiece = |name: &str| -> Option<&WingPieceConfig> {
        wingsConfig.and_then(|c| match name {
            "wingUL" => Some(&c.wingUL),
            "wingDL" => Some(&c.wingDL),
            "wingUR" => Some(&c.wingUR),
            "wingDR" => Some(&c.wingDR),
            _ => None,
        })
    };
    let resolveWingPos =
        |entry: &AssemblyEntry, ovr: Option<&AssemblyOverride>| -> AssemblyPosition {
            if let Some(o) = ovr {
                return o.position;
            }
            if let Some(p) = wingPiece(&entry.partName) {
                return AssemblyPosition { x: p.x, y: p.y };
            }
            entry.position
        };
    let resolveWingRot = |entry: &AssemblyEntry, ovr: Option<&AssemblyOverride>| -> f32 {
        if let Some(r) = ovr.and_then(|o| o.rotation) {
            return r;
        }
        if let Some(p) = wingPiece(&entry.partName) {
            return p.rotation;
        }
        entry.rotation
    };
    let resolveWingZ = |entry: &AssemblyEntry, ovr: Option<&AssemblyOverride>| -> i32 {
        if let Some(z) = ovr.and_then(|o| o.zOrder) {
            return z;
        }
        if let Some(p) = wingPiece(&entry.partName) {
            return p.zOrder;
        }
        entry.zOrder
    };

    // 上翼关节高度必须与 `applyBaseSizeFit` 等比缩回后的逻辑高度一致，避免高清或扩高上翼导致下翼错位。
    let upperWingPose = |upperName: &str| -> Option<(AssemblyPosition, f32, f32)> {
        let entry = entries
            .iter()
            .find(|e| e.partName == upperName && e.category == PartCategory::Wings)?;
        let ovr = overrides.get(&(entry.partName.clone(), entry.category));
        let pos = resolveWingPos(entry, ovr);
        let rotation = resolveWingRot(entry, ovr);
        let baseEntry = baseSizesMap.get(&baseSizes::keyFor("Wings", &entry.partName));
        let rawDim = {
            if let Some(session) = findSessionForPart(
                sessions,
                &skinDir,
                &params.skinName,
                entry.category,
                &entry.partName,
            ) {
                Some((session.state.width, session.state.height))
            } else {
                let pngPath = skinDir
                    .join("Wings")
                    .join(format!("{}.png", entry.partName));
                skinLoader::decodePart(&pngPath)
                    .ok()
                    .map(|d| (d.width, d.height))
            }
        };
        let effectiveH = match (rawDim, baseEntry) {
            (Some((rw, rh)), Some((bw, _))) if bw > 0 && rw > 0 && rw != bw => {
                fitHeightByWidth(rw, rh, bw) as f32
            }
            (Some((_, rh)), _) => rh as f32,
            (None, Some((_, bh))) => bh as f32,
            (None, None) => 32.0,
        };
        Some((pos, rotation, effectiveH * 0.5))
    };
    let lowerLAnchor = upperWingPose("wingUL");
    let lowerRAnchor = upperWingPose("wingUR");

    let accList =
        accessories::loadAccessories(&accessories::accessoriesPath(&skinRoot, &params.skinName));
    let mut accVirtuals: Vec<AssemblyEntry> = Vec::new();
    let mut accSpecs: HashMap<String, AccDrawSpec<'_>> = HashMap::new();
    for a in accList.iter().filter(|a| a.enabled) {
        if let Some(parent) = accessoryParentEntry(&table, &a.limb) {
            let tag = format!("__acc:{}", a.id);
            accSpecs.insert(
                tag.clone(),
                AccDrawSpec {
                    sprite: a.sprite.as_str(),
                    offX: a.offX,
                    offY: a.offY,
                    parentRot: parent.rotation,
                },
            );
            accVirtuals.push(AssemblyEntry {
                partName: tag,
                category: PartCategory::Accessories,
                position: parent.position,
                zOrder: parent.zOrder + a.z,
                flipX: parent.flipX,
                rotation: parent.rotation + a.rot,
                variants: None,
            });
        }
        if let Some(secs) = &a.secondaryLimbs {
            for (idx, sec) in secs.iter().enumerate() {
                let Some(secParent) = accessoryParentEntry(&table, &sec.limb) else {
                    continue;
                };
                let tag = format!("__acc:{}#{}", a.id, idx);
                accSpecs.insert(
                    tag.clone(),
                    AccDrawSpec {
                        sprite: sec.sprite.as_str(),
                        offX: sec.offX,
                        offY: sec.offY,
                        parentRot: secParent.rotation,
                    },
                );
                accVirtuals.push(AssemblyEntry {
                    partName: tag,
                    category: PartCategory::Accessories,
                    position: secParent.position,
                    zOrder: secParent.zOrder + sec.z,
                    flipX: secParent.flipX,
                    rotation: secParent.rotation + sec.rot,
                    variants: None,
                });
            }
        }
    }
    for v in &accVirtuals {
        entries.push(v);
    }

    entries.sort_by_key(|e| {
        let ovr = overrides.get(&(e.partName.clone(), e.category));
        if e.category == PartCategory::Wings {
            resolveWingZ(e, ovr)
        } else {
            ovr.and_then(|o| o.zOrder).unwrap_or(e.zOrder)
        }
    });

    let mut canvas = vec![0u8; (COMPOSITE_W * COMPOSITE_H * 4) as usize];
    for entry in entries {
        if entry.category == PartCategory::Accessories {
            let Some(spec) = accSpecs.get(&entry.partName) else {
                continue;
            };
            let Some((pickedName, rawW, rawH, rawPixels)) = pickPartPixels(
                sessions,
                &skinDir,
                &params.skinName,
                PartCategory::Accessories,
                spec.sprite,
                &[],
                params.isRight,
            ) else {
                continue;
            };
            let (partW, partH, pixels) = applyBaseSizeFit(
                &baseSizesMap,
                PartCategory::Accessories,
                &pickedName,
                spec.sprite,
                rawW,
                rawH,
                rawPixels,
            );
            let parentRad = -spec.parentRot.to_radians();
            let c = parentRad.cos();
            let s = parentRad.sin();
            let dx = (spec.offX as f32) * c - (spec.offY as f32) * s;
            let dy = (spec.offX as f32) * s + (spec.offY as f32) * c;
            let centerX = (COMPOSITE_W as i32) / 2 + entry.position.x + dx.round() as i32;
            let centerY = (COMPOSITE_H as i32) / 2 + entry.position.y + dy.round() as i32;
            imageOps::blitWithRotation(
                &mut canvas,
                COMPOSITE_W,
                COMPOSITE_H,
                &pixels,
                partW,
                partH,
                centerX,
                centerY,
                entry.rotation,
                entry.flipX,
            );
            renderZoneLightsForPart(
                &mut canvas,
                COMPOSITE_W,
                COMPOSITE_H,
                &skinRoot,
                &params.skinName,
                "Accessories",
                &pickedName,
                spec.sprite,
                partW,
                partH,
                centerX,
                centerY,
                entry.rotation,
                entry.flipX,
                params.timeSec,
            );
            renderZoneEffectsForPart(
                &mut canvas,
                COMPOSITE_W,
                COMPOSITE_H,
                &skinRoot,
                &params.skinName,
                "Accessories",
                &pickedName,
                spec.sprite,
                partW,
                partH,
                centerX,
                centerY,
                entry.rotation,
                entry.flipX,
                params.timeSec,
                sessions,
            );
            continue;
        }

        let actualBase = resolveActualPartName(
            &skinDir,
            entry.category,
            &entry.partName,
            sessions,
            &params.skinName,
        );
        let sideChar = if entry.zOrder >= 0 { 'F' } else { 'B' };
        let sidedNames = sidedCandidateNames(&actualBase, sideChar);
        let Some((pickedName, rawW, rawH, rawPixels)) = pickPartPixels(
            sessions,
            &skinDir,
            &params.skinName,
            entry.category,
            &actualBase,
            &sidedNames,
            params.isRight,
        ) else {
            continue;
        };
        let (partW, partH, pixels) = applyBaseSizeFit(
            &baseSizesMap,
            entry.category,
            &pickedName,
            &actualBase,
            rawW,
            rawH,
            rawPixels,
        );

        let ovr = overrides.get(&(entry.partName.clone(), entry.category));
        let mut pos;
        let mut rotation;
        let flipX;
        if entry.category == PartCategory::Wings {
            pos = resolveWingPos(entry, ovr);
            rotation = resolveWingRot(entry, ovr);
            flipX = ovr.and_then(|o| o.flipX).unwrap_or(entry.flipX);
        } else {
            pos = ovr.map(|o| o.position).unwrap_or(entry.position);
            rotation = ovr.and_then(|o| o.rotation).unwrap_or(entry.rotation);
            flipX = ovr.and_then(|o| o.flipX).unwrap_or(entry.flipX);
        }

        if entry.category == PartCategory::Wings {
            let anchor = match entry.partName.as_str() {
                "wingDL" => lowerLAnchor.as_ref(),
                "wingDR" => lowerRAnchor.as_ref(),
                _ => None,
            };
            if let Some((rootPos, rootRot, halfH)) = anchor {
                let localX = pos.x as f32;
                let localY = halfH + pos.y as f32;
                let rad = -rootRot.to_radians();
                let c = rad.cos();
                let s = rad.sin();
                let dx = localX * c - localY * s;
                let dy = localX * s + localY * c;
                pos = AssemblyPosition {
                    x: rootPos.x + dx.round() as i32,
                    y: rootPos.y + dy.round() as i32,
                };
                rotation += rootRot;
            }
        }

        let centerX = (COMPOSITE_W as i32) / 2 + pos.x;
        let centerY = (COMPOSITE_H as i32) / 2 + pos.y;
        imageOps::blitWithRotation(
            &mut canvas,
            COMPOSITE_W,
            COMPOSITE_H,
            &pixels,
            partW,
            partH,
            centerX,
            centerY,
            rotation,
            flipX,
        );
        let catDir = categoryDir(entry.category);
        renderZoneLightsForPart(
            &mut canvas,
            COMPOSITE_W,
            COMPOSITE_H,
            &skinRoot,
            &params.skinName,
            catDir,
            &pickedName,
            &actualBase,
            partW,
            partH,
            centerX,
            centerY,
            rotation,
            flipX,
            params.timeSec,
        );
        renderZoneEffectsForPart(
            &mut canvas,
            COMPOSITE_W,
            COMPOSITE_H,
            &skinRoot,
            &params.skinName,
            catDir,
            &pickedName,
            &actualBase,
            partW,
            partH,
            centerX,
            centerY,
            rotation,
            flipX,
            params.timeSec,
            sessions,
        );
    }

    Ok(CompositeResult {
        width: COMPOSITE_W,
        height: COMPOSITE_H,
        pixels: canvas,
    })
}

fn accessoryParentEntry<'a>(
    table: &'a assemblyTable::AssemblyTable,
    limb: &str,
) -> Option<&'a AssemblyEntry> {
    let (base, sideSign): (&str, Option<i32>) = match limb {
        "Head" => {
            return table.parts.iter().find(|e| {
                e.partName == "experimentHeadBack"
                    && matches!(
                        e.variants.as_ref().and_then(|v| v.headVariant.as_ref()),
                        Some(HeadVariant::Default)
                    )
            })
        }
        "UpTorso" => ("experimentUpTorso", None),
        "DownTorso" => ("experimentDownTorso", None),
        "Tail" => ("experimentTail", None),
        "HandF" | "Hand" => ("experimentHandF", None),
        "HandB" => ("experimentHandB", None),
        "UpArmF" | "UpArm" => ("experimentUpArm", Some(1)),
        "UpArmB" => ("experimentUpArm", Some(-1)),
        "DownArmF" | "DownArm" => ("experimentDownArm", Some(1)),
        "DownArmB" => ("experimentDownArm", Some(-1)),
        "ThighF" | "Thigh" => ("experimentThigh", Some(1)),
        "ThighB" => ("experimentThigh", Some(-1)),
        "CrusF" | "Crus" => ("experimentCrus", Some(1)),
        "CrusB" => ("experimentCrus", Some(-1)),
        "FootF" | "Foot" => ("experimentFoot", Some(1)),
        "FootB" => ("experimentFoot", Some(-1)),
        _ => (limb, None),
    };
    table.parts.iter().find(|e| {
        if e.partName != base {
            return false;
        }
        match sideSign {
            None => true,
            Some(1) => e.zOrder >= 0,
            Some(-1) => e.zOrder < 0,
            _ => true,
        }
    })
}

fn variantMatches(
    variants: &Option<AssemblyVariants>,
    orientation: &Orientation,
    expressionIndex: u8,
    headVariant: &Option<HeadVariant>,
) -> bool {
    let Some(v) = variants else {
        return true;
    };
    if let Some(o) = &v.orientation {
        if o != orientation {
            return false;
        }
    }
    if let Some(idx) = v.expressionIndex {
        if idx != expressionIndex {
            return false;
        }
    }
    if let Some(hv) = &v.headVariant {
        let effective = headVariant.clone().unwrap_or(HeadVariant::Default);
        if hv != &effective {
            return false;
        }
    }
    true
}

/// 在当前 `skinDir` 与分类下查找内存会话：先精确键命中，再按大小写无关回退，杜绝跨 `skinRoot` 同名皮肤串图。
fn findSessionForPart<'a>(
    sessions: &'a HashMap<String, PartSession>,
    skinDir: &Path,
    skinName: &str,
    category: PartCategory,
    partName: &str,
) -> Option<&'a PartSession> {
    let exactKey = partIdKey(skinName, category, partName);
    if let Some(session) = sessions.get(&exactKey).filter(|s| s.skinDir == skinDir) {
        return Some(session);
    }
    let prefix = format!("{}::{}::", skinName, categoryDir(category));
    sessions.iter().find_map(|(k, s)| {
        if s.skinDir != skinDir {
            return None;
        }
        k.strip_prefix(&prefix)
            .filter(|stem| stem.eq_ignore_ascii_case(partName))
            .map(|_| s)
    })
}

fn matchStemForDefaultName(defaultName: &str, stems: &[String]) -> Option<String> {
    // 优先精确匹配，再做大小写无关命中（保证 Windows 下 `experimenteyelockedin` 也能命中内存会话键）。
    if stems.iter().any(|s| s == defaultName) {
        return Some(defaultName.to_string());
    }
    if let Some(hit) = stems.iter().find(|s| s.eq_ignore_ascii_case(defaultName)) {
        return Some(hit.clone());
    }
    let lemma = defaultName.strip_prefix("experiment")?;
    if lemma.is_empty() {
        return None;
    }
    let aliases: &[&str] = match lemma {
        "UpTorso" => &["milkytorso", "experimenttorso"],
        "DownTorso" => &["milkydowntorso"],
        "DownArm" => &["mildownarm"],
        "HandF" => &["experimentHand", "duneHand", "milkyhandf", "Hand"],
        "HandB" => &["experimentHandAlt", "experimentHand", "duneHandAlt", "duneHand", "milkyhandb", "HandAlt", "Hand"],
        "HeadBackMouth" => &["experimentHeadMouth", "experimentheadbackmouthopen", "milkyheadbackmouthopen", "duneHeadMouth"],
        "HeadBackMouthMini" => &["experimentHeadMouthHalf", "experimentheadbackmouthhalfopen", "milkyheadbackmouthhalfopen", "duneHeadMouthHalf"],
        "HeadDisfigured1" => &["experimentDisfigured", "experimentdisfigure1", "milkydisfigure1", "duneDisfigured"],
        "HeadDisfigured1Healed" => &["experimentDisfiguredHealed", "experimentdisfigure1healed", "milkydisfigure1healed", "duneDisfiguredHealed"],
        "HeadDisfigured2" => &["experimentdisfigure2", "milkydisfigure2", "experimentDisfigured", "duneDisfigured"],
        "HeadDisfigured2Healed" => &["experimentdisfigure2healed", "milkydisfigure2healed", "experimentDisfiguredHealed", "duneDisfiguredHealed"],
        "HeadDisfigured3" => &["experimentdisfigure2", "milkydisfigure2", "experimentdisfigure1", "milkydisfigure1", "experimentDisfigured", "duneDisfigured"],
        "HeadDisfigured3Healed" => &["experimentdisfigure2healed", "milkydisfigure2healed", "experimentdisfigure1healed", "milkydisfigure1healed", "experimentDisfiguredHealed", "duneDisfiguredHealed"],
        "EyeClosed" => &["experimentEyesClosed", "duneEyesClosed"],
        "EyeHalfClosed" => &["experimentEyesHalfClosed", "duneEyesHalfClosed"],
        _ => &[],
    };
    for alias in aliases {
        if let Some(hit) = stems.iter().find(|s| s.eq_ignore_ascii_case(alias)) {
            return Some(hit.clone());
        }
    }
    let lemmaLower = lemma.to_ascii_lowercase();
    stems
        .iter()
        .find(|s| s.to_ascii_lowercase().ends_with(&lemmaLower))
        .cloned()
}

/// 当默认 `experiment*` 贴图不存在时，按大小写无关、跨角色别名与词根回退匹配真实贴图名。
pub(super) fn resolveActualPartName(
    skinDir: &Path,
    category: PartCategory,
    defaultName: &str,
    sessions: &HashMap<String, PartSession>,
    skinName: &str,
) -> String {
    if let Some(session) = findSessionForPart(sessions, skinDir, skinName, category, defaultName) {
        return session.partName.clone();
    }

    let catDirName = categoryDir(category);
    let mut stems: Vec<String> = Vec::new();
    let mut allStems: Vec<String> = Vec::new();
    // 与 `partIdKey`（`{skinName}::{catDir}::{partName}`）对齐且校验 `skinDir`，防止同名皮肤跨根目录串图。
    let sessionPrefix = format!("{}::{}::", skinName, catDirName);
    for (key, session) in sessions {
        if session.skinDir != skinDir {
            continue;
        }
        if let Some(stem) = key.strip_prefix(&sessionPrefix) {
            allStems.push(stem.to_string());
            if !stem.starts_with("R_") {
                stems.push(stem.to_string());
            }
        }
    }
    let dir = skinDir.join(catDirName);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = fname.to_ascii_lowercase();
            if !lower.ends_with(".png") || lower.ends_with(".zones.png") {
                continue;
            }
            let Some(stem) = Path::new(fname).file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            allStems.push(stem.to_string());
            if !stem.starts_with("R_") {
                stems.push(stem.to_string());
            }
        }
    }
    stems.sort();
    stems.dedup();
    if let Some(hit) = matchStemForDefaultName(defaultName, &stems) {
        return hit;
    }

    // 兜底：当磁盘/会话仅存在 `R_*`、`*Alt` 或单侧 `*F`/`*B` 时，剥离前后缀推导基名供后续 `pickPartPixels` 命中。
    let mut derived: Vec<String> = Vec::new();
    for s in &allStems {
        let noOrient = s.strip_prefix("R_").unwrap_or(s);
        if noOrient != s {
            derived.push(noOrient.to_string());
        }
        if noOrient.len() > 3
            && noOrient.is_char_boundary(noOrient.len() - 3)
            && noOrient[noOrient.len() - 3..].eq_ignore_ascii_case("alt")
        {
            derived.push(noOrient[..noOrient.len() - 3].to_string());
        } else if noOrient.len() > 1 && (noOrient.ends_with('F') || noOrient.ends_with('B')) {
            derived.push(noOrient[..noOrient.len() - 1].to_string());
        }
    }
    derived.sort();
    derived.dedup();
    matchStemForDefaultName(defaultName, &derived).unwrap_or_else(|| defaultName.to_string())
}

pub(super) fn sidedCandidateNames(actualBase: &str, side: char) -> Vec<String> {
    if side != 'F' && side != 'B' {
        return Vec::new();
    }
    let lower = actualBase.to_ascii_lowercase();
    // B 侧命中 `*Alt` 基名（如 `duneHandAlt`）时，把原名置于首位并补剥 `Alt` 换 `B` 备选，
    // 确保 `pickPartPixels` 按 `R_*Alt > R_*B > *Alt > *B` 顺序探测。
    if side == 'B'
        && lower.ends_with("alt")
        && actualBase.len() > 3
        && actualBase.is_char_boundary(actualBase.len() - 3)
    {
        let stem = &actualBase[..actualBase.len() - 3];
        return vec![actualBase.to_string(), format!("{}B", stem)];
    }
    // 已带侧向后缀（`*Alt`、`HandF`/`HandB` 或大写 `F`/`B`）时不再重复拼接，防止生成 `duneHandFF`。
    if actualBase.ends_with('F')
        || actualBase.ends_with('B')
        || lower.ends_with("alt")
        || lower.ends_with("handf")
        || lower.ends_with("handb")
    {
        return Vec::new();
    }
    const ALT_SUFFIXES: &[&str] = &["uparm", "downarm", "hand", "thigh"];
    const SHARED_SUFFIXES: &[&str] = &[
        "uparm", "downarm", "hand", "thigh", "crus", "foot",
        "uptorso", "downtorso", "head", "headback", "tail",
        "mildownarm", "milkytorso", "experimenttorso",
    ];
    let supportsAlt = side == 'B' && ALT_SUFFIXES.iter().any(|l| lower.ends_with(l));
    let supportsSide = SHARED_SUFFIXES.iter().any(|s| lower.ends_with(s));

    let mut out = Vec::with_capacity(2);
    if supportsAlt && lower.starts_with("dune") {
        out.push(format!("{}Alt", actualBase));
        if supportsSide {
            out.push(format!("{}{}", actualBase, side));
        }
        return out;
    }
    if supportsSide {
        out.push(format!("{}{}", actualBase, side));
    }
    if supportsAlt {
        out.push(format!("{}Alt", actualBase));
    }
    out
}

/// 磁盘查找目标 `.png`：先走精确路径，未命中时按大小写无关扫描目录（保障 macOS/Linux 大小写敏感 FS 不漏读）。
fn findDiskPng(catDir: &Path, name: &str) -> Option<(String, std::path::PathBuf)> {
    let exact = catDir.join(format!("{}.png", name));
    if exact.exists() {
        return Some((name.to_string(), exact));
    }
    let rd = std::fs::read_dir(catDir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !fname.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        let Some(stem) = Path::new(fname).file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.eq_ignore_ascii_case(name) {
            return Some((stem.to_string(), p));
        }
    }
    None
}

/// 按 `R_<sided...> -> R_<base> -> <sided...> -> <base>` 优先级依次查询内存会话与磁盘 PNG，并返回实际命中的部件名。
pub(super) fn pickPartPixels(
    sessions: &HashMap<String, PartSession>,
    skinDir: &Path,
    skinName: &str,
    category: PartCategory,
    basePart: &str,
    sided: &[String],
    isRight: bool,
) -> Option<(String, u32, u32, Vec<u8>)> {
    let pushUnique = |vec: &mut Vec<String>, item: String| {
        if !vec.iter().any(|x| x == &item) {
            vec.push(item);
        }
    };
    let mut candidates: Vec<String> = Vec::with_capacity(sided.len() * 2 + 2);
    if isRight {
        for s in sided {
            pushUnique(&mut candidates, format!("R_{}", s));
        }
        pushUnique(&mut candidates, format!("R_{}", basePart));
    }
    for s in sided {
        pushUnique(&mut candidates, s.clone());
    }
    pushUnique(&mut candidates, basePart.to_string());

    let catDir = skinDir.join(categoryDir(category));
    for name in candidates {
        if let Some(session) = findSessionForPart(sessions, skinDir, skinName, category, &name) {
            return Some((
                session.partName.clone(),
                session.state.width,
                session.state.height,
                imageOps::flatten(&session.state),
            ));
        }
        if let Some((actualName, png)) = findDiskPng(&catDir, &name) {
            if let Ok(d) = skinLoader::decodePart(&png) {
                return Some((actualName, d.width, d.height, d.pixels));
            }
        }
    }
    None
}

/// 按目标基准宽度等比推算高度，与游戏端 `SkinSync` 的 `ppu = 8 * (tex.width / baseSize.x)` 保持一致。
pub(super) fn fitHeightByWidth(w: u32, h: u32, bw: u32) -> u32 {
    (((h as u64) * (bw as u64) + (w as u64 / 2)) / (w as u64)).max(1) as u32
}

/// 命中 `baseSizes` 且宽度不同时按宽度等比缩回，不按目标高度独立拉伸，防止高耳/扩画布贴图被压扁。
pub(super) fn applyBaseSizeFit(
    map: &baseSizes::BaseSizes,
    category: PartCategory,
    primaryName: &str,
    fallbackName: &str,
    w: u32,
    h: u32,
    pixels: Vec<u8>,
) -> (u32, u32, Vec<u8>) {
    let catDir = categoryDir(category);
    let primaryKey = baseSizes::keyFor(catDir, primaryName);
    let noOrient = primaryName.strip_prefix("R_").unwrap_or(primaryName);
    let target = map
        .get(&primaryKey)
        .or_else(|| {
            if noOrient != primaryName {
                map.get(&baseSizes::keyFor(catDir, noOrient))
            } else {
                None
            }
        })
        .or_else(|| {
            if primaryName != fallbackName {
                map.get(&baseSizes::keyFor(catDir, fallbackName))
            } else {
                None
            }
        });
    match target {
        Some((bw, _bh)) if bw > 0 && w > 0 && w != bw => {
            let targetH = fitHeightByWidth(w, h, bw);
            let scaled = imageOps::scaleNearest(&pixels, w, h, bw, targetH);
            (bw, targetH, scaled)
        }
        _ => (w, h, pixels),
    }
}
