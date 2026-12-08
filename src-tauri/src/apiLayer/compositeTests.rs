// `apiLayer` 静态角色合成与动作捕捉合成单元测试。

use super::motionComposite::buildMotionCompositeEntries;
use super::tests::{writeTinyPng, TempDir};
use super::*;
use crate::assemblyTable::{
    AssemblyEntry, AssemblyPosition, AssemblyTable, AssemblyVariants, HeadVariant, Orientation,
};
use std::fs;
use std::path::Path;

fn writeAssembly(path: &Path, parts: Vec<AssemblyEntry>) {
    let bytes = serde_json::to_vec(&AssemblyTable { parts }).unwrap();
    fs::write(path, bytes).unwrap();
}

fn writeRowPng(path: &Path, colors: &[[u8; 4]]) {
    let w = colors.len() as u32;
    let mut buf = image::RgbaImage::new(w, 1);
    for (x, c) in colors.iter().enumerate() {
        buf.put_pixel(x as u32, 0, image::Rgba(*c));
    }
    buf.save(path).unwrap();
}

fn pixelAt(result: &CompositeResult, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * result.width + x) as usize) * 4;
    [
        result.pixels[i],
        result.pixels[i + 1],
        result.pixels[i + 2],
        result.pixels[i + 3],
    ]
}

fn bodyEntry(
    name: &str,
    zOrder: i32,
    flipX: bool,
    variants: Option<AssemblyVariants>,
) -> AssemblyEntry {
    AssemblyEntry {
        partName: name.into(),
        category: PartCategory::Body,
        position: AssemblyPosition { x: 0, y: 0 },
        zOrder,
        flipX,
        rotation: 0.0,
        variants,
    }
}

fn compositeOf(api: &CoreApi, root: &Path, orientation: Orientation) -> CompositeResult {
    api.getCompositeImage(CompositeParams {
        skinRoot: root.to_string_lossy().into_owned(),
        skinName: "st1".into(),
        orientation,
        expressionIndex: 0,
        headVariant: None,
        timeSec: 0.0,
        isRight: false,
    })
    .expect("composite")
}

#[test]
fn compositeReturnsHundredByHundredCanvas() {
    let tmp = TempDir::new();
    let bodyDir = tmp.path().join("st1").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeTinyPng(&bodyDir.join("head.png"), [255, 0, 0, 255]);
    writeAssembly(
        &tmp.path().join("assembly.json"),
        vec![bodyEntry("head", 100, false, None)],
    );
    let api = CoreApi::new();
    let result = compositeOf(&api, tmp.path(), Orientation::Front);
    assert_eq!(result.width, 100);
    assert_eq!(result.height, 100);
    assert_eq!(result.pixels.len(), 40_000);
    assert_eq!(pixelAt(&result, 50, 50), [255, 0, 0, 255]);
    assert_eq!(pixelAt(&result, 0, 0), [0, 0, 0, 0]);
}

#[test]
fn compositeRespectsZOrder() {
    let tmp = TempDir::new();
    let bodyDir = tmp.path().join("st1").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeTinyPng(&bodyDir.join("bottom.png"), [255, 0, 0, 255]);
    writeTinyPng(&bodyDir.join("top.png"), [0, 0, 255, 255]);
    writeAssembly(
        &tmp.path().join("assembly.json"),
        vec![
            bodyEntry("bottom", 10, false, None),
            bodyEntry("top", 100, false, None),
        ],
    );
    let api = CoreApi::new();
    let result = compositeOf(&api, tmp.path(), Orientation::Front);
    assert_eq!(pixelAt(&result, 50, 50), [0, 0, 255, 255]);
}

#[test]
fn compositeFlipsXWhenRequested() {
    let tmp = TempDir::new();
    let bodyDir = tmp.path().join("st1").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeRowPng(
        &bodyDir.join("row.png"),
        &[[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]],
    );
    writeAssembly(
        &tmp.path().join("assembly.json"),
        vec![bodyEntry("row", 100, true, None)],
    );
    let api = CoreApi::new();
    let result = compositeOf(&api, tmp.path(), Orientation::Front);
    assert_eq!(pixelAt(&result, 49, 50), [0, 0, 255, 255]);
    assert_eq!(pixelAt(&result, 50, 50), [0, 255, 0, 255]);
    assert_eq!(pixelAt(&result, 51, 50), [255, 0, 0, 255]);
}

#[test]
fn compositeFiltersByVariants() {
    let tmp = TempDir::new();
    let bodyDir = tmp.path().join("st1").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeTinyPng(&bodyDir.join("a.png"), [255, 0, 0, 255]);
    writeTinyPng(&bodyDir.join("b.png"), [0, 0, 255, 255]);
    writeAssembly(
        &tmp.path().join("assembly.json"),
        vec![
            bodyEntry(
                "a",
                100,
                false,
                Some(AssemblyVariants {
                    orientation: Some(Orientation::Front),
                    expressionIndex: None,
                    headVariant: None,
                }),
            ),
            bodyEntry(
                "b",
                100,
                false,
                Some(AssemblyVariants {
                    orientation: Some(Orientation::Back),
                    expressionIndex: None,
                    headVariant: None,
                }),
            ),
        ],
    );
    let api = CoreApi::new();
    let front = compositeOf(&api, tmp.path(), Orientation::Front);
    assert_eq!(pixelAt(&front, 50, 50), [255, 0, 0, 255]);
    let back = compositeOf(&api, tmp.path(), Orientation::Back);
    assert_eq!(pixelAt(&back, 50, 50), [0, 0, 255, 255]);
}

#[test]
fn compositePrefersSessionPixelsOverDisk() {
    let tmp = TempDir::new();
    let bodyDir = tmp.path().join("st1").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeTinyPng(&bodyDir.join("head.png"), [255, 0, 0, 255]);
    writeAssembly(
        &tmp.path().join("assembly.json"),
        vec![bodyEntry("head", 100, false, None)],
    );
    let api = CoreApi::new();
    let loaded = api
        .loadPartImage(LoadPartParams {
            skinRoot: tmp.path().to_string_lossy().into_owned(),
            skinName: "st1".into(),
            category: PartCategory::Body,
            partName: "head".into(),
        })
        .expect("load");
    api.applyBrush(BrushParams {
        partId: loaded.partId,
        cx: 0,
        cy: 0,
        brushSize: 1,
        color: [0, 0, 255, 255],
        symmetry: None,
    })
    .expect("brush");
    let result = compositeOf(&api, tmp.path(), Orientation::Front);
    assert_eq!(pixelAt(&result, 50, 50), [0, 0, 255, 255]);
}

#[test]
fn motionCompositeUsesBoundsCenterForTail() {
    let frame = MotionCaptureFrame {
        t: 0.0,
        isRight: false,
        expression: 0,
        limbs: vec![MotionCaptureLimb {
            name: "Tail".into(),
            limbNum: -1,
            px: 0.0,
            py: -0.353,
            pz: 0.0,
            rotZ: 18.0,
            scaleX: 1.0,
            scaleY: 1.0,
            sortingOrder: 0,
            visible: true,
            bcx: 0.25,
            bcy: -0.5,
            spriteName: "experimentTail".into(),
            pivotU: 0.5,
            pivotV: 0.5,
            spriteW: 56.0,
            spriteH: 20.0,
        }],
    };

    let entries = buildMotionCompositeEntries(&frame, 0, &None);
    let tail = entries
        .iter()
        .find(|(entry, _)| entry.partName == "experimentTail")
        .map(|(entry, _)| entry)
        .expect("tail entry");

    assert_eq!(tail.position.x, 2);
    assert_eq!(tail.position.y, 4);
    assert_eq!(tail.rotation, 18.0);
}

#[test]
fn motionCompositeAllowsExpressionAndHeadOverridesIncludingLockedIn() {
    let frame = MotionCaptureFrame {
        t: 0.0,
        isRight: false,
        expression: 6,
        limbs: vec![MotionCaptureLimb {
            name: "Head".into(),
            limbNum: 0,
            px: 1.0,
            py: 2.0,
            pz: 0.0,
            rotZ: 347.0,
            scaleX: 1.0,
            scaleY: 1.0,
            sortingOrder: 50,
            visible: true,
            bcx: 1.0,
            bcy: 2.0,
            spriteName: "experimentHeadBack".into(),
            pivotU: 0.5,
            pivotV: 0.5,
            spriteW: 30.0,
            spriteH: 26.0,
        }],
    };

    let entries = buildMotionCompositeEntries(&frame, 7, &Some(HeadVariant::Mouth));
    assert!(entries
        .iter()
        .any(|(entry, _)| entry.partName == "experimentHeadBackMouth"));
    assert!(entries
        .iter()
        .any(|(entry, _)| entry.partName == "experimentEyeLockedIn"));
    assert!(!entries
        .iter()
        .any(|(entry, _)| entry.partName == "experimentEyeHappy"));
}

#[test]
fn motionCompositeUsesUnsavedSessionPixels() {
    let tmp = TempDir::new();
    let bodyDir = tmp.path().join("st1").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeTinyPng(&bodyDir.join("experimentUpTorso.png"), [255, 0, 0, 255]);

    let capturePath = tmp.path().join("motion.json");
    let capture = MotionCaptureFile {
        version: 3,
        modVersion: "1.0.0".into(),
        startedAtUnixMs: 0,
        playerName: "Body".into(),
        frameCount: 1,
        frames: vec![MotionCaptureFrame {
            t: 0.0,
            isRight: false,
            expression: 0,
            limbs: vec![MotionCaptureLimb {
                name: "UpTorso".into(),
                limbNum: 1,
                px: 0.0,
                py: 0.0,
                pz: 0.0,
                rotZ: 0.0,
                scaleX: 1.0,
                scaleY: 1.0,
                sortingOrder: 20,
                visible: true,
                bcx: 0.0,
                bcy: 0.0,
                spriteName: "experimentUpTorso".into(),
                pivotU: 0.5,
                pivotV: 0.5,
                spriteW: 1.0,
                spriteH: 1.0,
            }],
        }],
    };
    fs::write(&capturePath, serde_json::to_vec(&capture).unwrap()).unwrap();

    let api = CoreApi::new();
    let loaded = api
        .loadPartImage(LoadPartParams {
            skinRoot: tmp.path().to_string_lossy().into_owned(),
            skinName: "st1".into(),
            category: PartCategory::Body,
            partName: "experimentUpTorso".into(),
        })
        .expect("load part");
    api.applyBrush(BrushParams {
        partId: loaded.partId,
        cx: 0,
        cy: 0,
        brushSize: 1,
        color: [0, 0, 255, 255],
        symmetry: None,
    })
    .expect("paint unsaved");

    let result = api
        .getMotionCompositeImage(MotionCompositeParams {
            skinRoot: tmp.path().to_string_lossy().into_owned(),
            skinName: "st1".into(),
            capturePath: capturePath.to_string_lossy().into_owned(),
            frameIndex: 0,
            expressionIndex: 0,
            headVariant: None,
            timeSec: 0.0,
        })
        .expect("motion composite");

    let i = ((50 * result.width + 50) as usize) * 4;
    assert_eq!(&result.pixels[i..i + 4], &[0, 0, 255, 255]);
}

#[test]
fn applyBaseSizeFitPreservesAspectForTallEarsAndHdParts() {
    let mut raw = HashMap::new();
    raw.insert("Head/experimentHeadBack".to_string(), (26, 12));
    let map = crate::baseSizes::BaseSizes::fromMap(raw);

    // 宽度等于基准宽度（26），高度扩展到 24 画高耳朵：必须原样保留 26x24，不得压扁成 26x12。
    let tallPx = vec![255u8; (26 * 24 * 4) as usize];
    let (w1, h1, px1) = super::composite::applyBaseSizeFit(
        &map,
        PartCategory::Head,
        "experimentHeadBack",
        "experimentHeadBack",
        26,
        24,
        tallPx.clone(),
    );
    assert_eq!((w1, h1), (26, 24));
    assert_eq!(px1.len(), tallPx.len());

    // 2x 高清高耳朵（52x48）：按宽度 26/52 = 0.5 等比缩回 26x24，仍保留 24 高度而非压扁到 12。
    let hdTallPx = vec![128u8; (52 * 48 * 4) as usize];
    let (w2, h2, px2) = super::composite::applyBaseSizeFit(
        &map,
        PartCategory::Head,
        "experimentHeadBack",
        "experimentHeadBack",
        52,
        48,
        hdTallPx,
    );
    assert_eq!((w2, h2), (26, 24));
    assert_eq!(px2.len(), (26 * 24 * 4) as usize);
}

#[test]
fn compositeResolvesDunePrefixedHandsAltAndHeadEyeVariants() {
    let tmp = TempDir::new();
    let skinDir = tmp.path().join("duneExp");
    let bodyDir = skinDir.join("Body");
    let headDir = skinDir.join("Head");
    fs::create_dir_all(&bodyDir).unwrap();
    fs::create_dir_all(&headDir).unwrap();

    // 模拟 dune.zip：experiment* 前缀但使用 Hand/HandAlt、UpArmAlt、HeadMouth、EyesClosed、全小写 eyelockedin。
    writeTinyPng(&bodyDir.join("experimentHand.png"), [255, 0, 0, 255]);
    writeTinyPng(&bodyDir.join("experimentHandAlt.png"), [0, 255, 0, 255]);
    writeTinyPng(&bodyDir.join("experimentUpArm.png"), [200, 200, 0, 255]);
    writeTinyPng(&bodyDir.join("experimentUpArmAlt.png"), [0, 0, 255, 255]);
    writeTinyPng(&headDir.join("experimentHeadBack.png"), [120, 120, 120, 255]);
    writeTinyPng(&headDir.join("experimentHeadMouth.png"), [255, 200, 0, 255]);
    writeTinyPng(&headDir.join("experimentEyesClosed.png"), [0, 255, 255, 255]);
    writeTinyPng(&headDir.join("experimenteyelockedin.png"), [200, 0, 200, 255]);

    let api = CoreApi::new();
    let rootStr = tmp.path().to_string_lossy().into_owned();

    // 1. 验证前景手命中 experimentHand（红）、背景手命中 experimentHandAlt（绿）、背景大臂命中 experimentUpArmAlt（蓝）。
    let base = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr.clone(),
            skinName: "duneExp".into(),
            orientation: Orientation::Front,
            expressionIndex: 2,
            headVariant: Some(HeadVariant::Mouth),
            isRight: false,
            timeSec: 0.0,
        })
        .expect("composite");
    let pxAt = |x: i32, y: i32| -> [u8; 4] {
        let i = ((y as u32 * base.width + x as u32) as usize) * 4;
        [
            base.pixels[i],
            base.pixels[i + 1],
            base.pixels[i + 2],
            base.pixels[i + 3],
        ]
    };
    assert_eq!(pxAt(50 + 12, 50 + 2), [255, 0, 0, 255], "HandF should fall back to experimentHand");
    assert_eq!(pxAt(50 - 1, 50 + 2), [0, 255, 0, 255], "HandB should fall back to experimentHandAlt");
    assert_eq!(pxAt(50 + 1, 50 - 11), [0, 0, 255, 255], "UpArm B should pick experimentUpArmAlt");
    // 头部 (50+10, 50-19) 上方覆盖 EyesClosed（青色）；expression 0 不存在 EyeOpen 时应直接显露 HeadMouth（黄色）。
    assert_eq!(pxAt(50 + 10, 50 - 19), [0, 255, 255, 255], "expression 2 should hit experimentEyesClosed");
    let mouthOnly = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr.clone(),
            skinName: "duneExp".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: Some(HeadVariant::Mouth),
            isRight: false,
            timeSec: 0.0,
        })
        .expect("mouth composite");
    let mi = (((50 - 19) as u32 * mouthOnly.width + (50 + 10) as u32) as usize) * 4;
    assert_eq!(
        &mouthOnly.pixels[mi..mi + 4],
        &[255, 200, 0, 255],
        "HeadVariant::Mouth should hit experimentHeadMouth"
    );

    // 2. 验证 expression 7 命中全小写 experimenteyelockedin 且读取内存未保存修改（Windows 大小写无关下也不失步）。
    let loadedEye = api
        .loadPartImage(LoadPartParams {
            skinRoot: rootStr.clone(),
            skinName: "duneExp".into(),
            category: PartCategory::Head,
            partName: "experimenteyelockedin".into(),
        })
        .expect("load lowercase eye");
    api.applyBrush(BrushParams {
        partId: loadedEye.partId,
        cx: 0,
        cy: 0,
        brushSize: 1,
        color: [42, 99, 180, 255],
        symmetry: None,
    })
    .expect("brush");

    let lockedRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr,
            skinName: "duneExp".into(),
            orientation: Orientation::Front,
            expressionIndex: 7,
            headVariant: Some(HeadVariant::Mouth),
            isRight: false,
            timeSec: 0.0,
        })
        .expect("locked composite");
    let hi = (((50 - 19) as u32 * lockedRes.width + (50 + 10) as u32) as usize) * 4;
    assert_eq!(
        &lockedRes.pixels[hi..hi + 4],
        &[42, 99, 180, 255],
        "expression 7 must pick canonical experimenteyelockedin session pixels"
    );
}

#[test]
fn compositeResolvesMilkyRenamedAndNativeDisfigured3() {
    let tmp = TempDir::new();
    let skinDir = tmp.path().join("milkyExp");
    let bodyDir = skinDir.join("Body");
    let headDir = skinDir.join("Head");
    fs::create_dir_all(&bodyDir).unwrap();
    fs::create_dir_all(&headDir).unwrap();

    // 模拟将 milky* 批量改前缀为 experiment*：experimenttorso、experimentheadbackmouthopen、experimentdisfigure2。
    writeTinyPng(&bodyDir.join("experimenttorso.png"), [10, 200, 30, 255]);
    writeTinyPng(&headDir.join("experimentheadbackmouthopen.png"), [220, 120, 40, 255]);
    writeTinyPng(&headDir.join("experimentdisfigure2.png"), [180, 40, 210, 255]);

    let api = CoreApi::new();
    let rootStr = tmp.path().to_string_lossy().into_owned();

    let mouthRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr.clone(),
            skinName: "milkyExp".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: Some(HeadVariant::Mouth),
            isRight: false,
            timeSec: 0.0,
        })
        .expect("milky mouth composite");
    let ti = (((50 - 10) as u32 * mouthRes.width + (50 + 6) as u32) as usize) * 4;
    assert_eq!(&mouthRes.pixels[ti..ti + 4], &[10, 200, 30, 255], "UpTorso should hit experimenttorso");
    let hi = (((50 - 19) as u32 * mouthRes.width + (50 + 10) as u32) as usize) * 4;
    assert_eq!(
        &mouthRes.pixels[hi..hi + 4],
        &[220, 120, 40, 255],
        "HeadVariant::Mouth should hit experimentheadbackmouthopen"
    );

    // 毁容 3 应平滑回退到 experimentdisfigure2（Milky 原版仅 2 阶毁容）。
    let d3Res = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr,
            skinName: "milkyExp".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: Some(HeadVariant::Disfigured3),
            isRight: false,
            timeSec: 0.0,
        })
        .expect("milky disfigured3 composite");
    let di = (((50 - 19) as u32 * d3Res.width + (50 + 10) as u32) as usize) * 4;
    assert_eq!(
        &d3Res.pixels[di..di + 4],
        &[180, 40, 210, 255],
        "HeadVariant::Disfigured3 should fall back to experimentdisfigure2"
    );
}

fn insertMemorySession(
    api: &CoreApi,
    skinDir: &Path,
    skinName: &str,
    category: PartCategory,
    partName: &str,
    color: [u8; 4],
) {
    let key = partIdKey(skinName, category, partName);
    let state = crate::imageOps::PartEditState {
        partName: partName.to_string(),
        width: 1,
        height: 1,
        layers: vec![crate::imageOps::Layer {
            id: "layer0".into(),
            name: "layer0".into(),
            visible: true,
            opacity: 255,
            pixels: color.to_vec(),
            transform: None,
        }],
    };
    let session = PartSession::new(
        state,
        0,
        skinDir.to_path_buf(),
        categoryDir(category),
        partName.to_string(),
    );
    api.sessions.lock().unwrap().insert(key, session);
}

#[test]
fn compositeRendersUnsavedNonExperimentSessionParts() {
    let tmp = TempDir::new();
    let rootStr = tmp.path().to_string_lossy().into_owned();
    let api = CoreApi::new();

    // 1. Dune 命名仅存于内存会话且磁盘无 PNG：duneUpArm（前侧）与 duneUpArmAlt（后侧）必须被合成渲染。
    let duneDir = tmp.path().join("memDune");
    insertMemorySession(&api, &duneDir, "memDune", PartCategory::Body, "duneUpArm", [240, 120, 30, 255]);
    insertMemorySession(&api, &duneDir, "memDune", PartCategory::Body, "duneUpArmAlt", [30, 160, 250, 255]);
    assert!(!duneDir.join("Body").join("duneUpArm.png").exists());
    assert!(!duneDir.join("Body").join("duneUpArmAlt.png").exists());

    let duneRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr.clone(),
            skinName: "memDune".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("memDune composite");
    assert_eq!(pixelAt(&duneRes, 50 + 3, 50 - 8), [240, 120, 30, 255], "unsaved duneUpArm session must render");
    assert_eq!(pixelAt(&duneRes, 50 + 1, 50 - 11), [30, 160, 250, 255], "unsaved duneUpArmAlt session must render");

    // 2. Milky 别名部件仅存于内存会话且磁盘无 PNG：milkytorso 必须命中 UpTorso 槽位。
    let milkyDir = tmp.path().join("memMilky");
    insertMemorySession(&api, &milkyDir, "memMilky", PartCategory::Body, "milkytorso", [15, 210, 90, 255]);
    assert!(!milkyDir.join("Body").join("milkytorso.png").exists());

    let milkyRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr.clone(),
            skinName: "memMilky".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("memMilky composite");
    assert_eq!(pixelAt(&milkyRes, 50 + 6, 50 - 10), [15, 210, 90, 255], "unsaved milkytorso session must render");

    // 3. 无前缀部件仅存于内存会话且磁盘无 PNG：UpTorso 必须按词根回退渲染。
    let bareDir = tmp.path().join("memBare");
    insertMemorySession(&api, &bareDir, "memBare", PartCategory::Body, "UpTorso", [210, 50, 190, 255]);
    assert!(!bareDir.join("Body").join("UpTorso.png").exists());

    let bareRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr,
            skinName: "memBare".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("memBare composite");
    assert_eq!(pixelAt(&bareRes, 50 + 6, 50 - 10), [210, 50, 190, 255], "unsaved UpTorso session must render");
}

#[test]
fn compositeRendersSplitDuneHandFAndRightOverride() {
    let tmp = TempDir::new();
    let rootStr = tmp.path().to_string_lossy().into_owned();
    let bodyDir = tmp.path().join("duneHandSkin").join("Body");
    fs::create_dir_all(&bodyDir).unwrap();
    writeTinyPng(&bodyDir.join("duneHand.png"), [255, 0, 0, 255]);
    writeTinyPng(&bodyDir.join("duneHandAlt.png"), [0, 255, 0, 255]);

    let api = CoreApi::new();
    // 拆分出 duneHandF 并刷成蓝色，再拆出 R_duneHandF / R_duneHandAlt。
    api.createSidePart(CreateSidePartParams {
        skinRoot: rootStr.clone(),
        skinName: "duneHandSkin".into(),
        category: PartCategory::Body,
        partName: "duneHand".into(),
        side: "F".into(),
    })
    .expect("split duneHandF");
    writeTinyPng(&bodyDir.join("R_duneHandF.png"), [255, 255, 0, 255]);
    writeTinyPng(&bodyDir.join("R_duneHandAlt.png"), [0, 255, 255, 255]);

    let loadedF = api
        .loadPartImage(LoadPartParams {
            skinRoot: rootStr.clone(),
            skinName: "duneHandSkin".into(),
            category: PartCategory::Body,
            partName: "duneHandF".into(),
        })
        .expect("load duneHandF");
    api.applyBrush(BrushParams {
        partId: loadedF.partId,
        cx: 0,
        cy: 0,
        brushSize: 1,
        color: [0, 0, 255, 255],
        symmetry: None,
    })
    .expect("paint duneHandF");

    let left = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr.clone(),
            skinName: "duneHandSkin".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("left composite");
    assert_eq!(pixelAt(&left, 50 + 12, 50 + 2), [0, 0, 255, 255], "duneHandF must override duneHand");
    assert_eq!(pixelAt(&left, 50 - 1, 50 + 2), [0, 255, 0, 255], "duneHandAlt must render on back hand");

    let right = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootStr,
            skinName: "duneHandSkin".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: true,
            timeSec: 0.0,
        })
        .expect("right composite");
    assert_eq!(pixelAt(&right, 50 + 12, 50 + 2), [255, 255, 0, 255], "R_duneHandF must render when facing right");
    assert_eq!(pixelAt(&right, 50 - 1, 50 + 2), [0, 255, 255, 255], "R_duneHandAlt must render when facing right");
}

#[test]
fn compositeRendersAltOnlyRightOnlyCaseInsensitiveAndIsolatesSkinRoot() {
    let tmpA = TempDir::new();
    let tmpB = TempDir::new();
    let rootA = tmpA.path().to_string_lossy().into_owned();
    let rootB = tmpB.path().to_string_lossy().into_owned();
    let api = CoreApi::new();

    // 1. 仅存在 duneUpArmAlt（无 duneUpArm）时，后侧命中 duneUpArmAlt 且前侧不误借用。
    let altBody = tmpA.path().join("altOnly").join("Body");
    fs::create_dir_all(&altBody).unwrap();
    writeTinyPng(&altBody.join("duneUpArmAlt.png"), [140, 40, 220, 255]);
    let altRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootA.clone(),
            skinName: "altOnly".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("altOnly");
    assert_eq!(pixelAt(&altRes, 50 + 1, 50 - 11), [140, 40, 220, 255]);
    assert_eq!(pixelAt(&altRes, 50 + 3, 50 - 8), [0, 0, 0, 0]);

    // 2. 仅存在 R_duneUpArm / R_duneUpArmAlt（无无前缀基名）时，朝右预览可命中。
    let rightBody = tmpA.path().join("rightOnly").join("Body");
    fs::create_dir_all(&rightBody).unwrap();
    writeTinyPng(&rightBody.join("R_duneUpArm.png"), [250, 140, 20, 255]);
    writeTinyPng(&rightBody.join("R_duneUpArmAlt.png"), [20, 200, 180, 255]);
    let rightRes = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootA.clone(),
            skinName: "rightOnly".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: true,
            timeSec: 0.0,
        })
        .expect("rightOnly");
    assert_eq!(pixelAt(&rightRes, 50 + 3, 50 - 8), [250, 140, 20, 255]);
    assert_eq!(pixelAt(&rightRes, 50 + 1, 50 - 11), [20, 200, 180, 255]);

    // 3. 小写内存会话 `duneuparmalt` 必须被 `pickPartPixels` 大小写无关命中，且跨 `skinRoot` 同名皮肤互不串图。
    let sameA = tmpA.path().join("sameSkin");
    insertMemorySession(&api, &sameA, "sameSkin", PartCategory::Body, "duneUpArm", [255, 10, 10, 255]);
    insertMemorySession(&api, &sameA, "sameSkin", PartCategory::Body, "duneuparmalt", [90, 180, 70, 255]);
    let resA = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootA,
            skinName: "sameSkin".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("sameSkin rootA");
    assert_eq!(pixelAt(&resA, 50 + 1, 50 - 11), [90, 180, 70, 255]);

    let sameBBody = tmpB.path().join("sameSkin").join("Body");
    fs::create_dir_all(&sameBBody).unwrap();
    writeTinyPng(&sameBBody.join("duneUpArm.png"), [10, 10, 255, 255]);
    let resB = api
        .getCompositeImage(CompositeParams {
            skinRoot: rootB,
            skinName: "sameSkin".into(),
            orientation: Orientation::Front,
            expressionIndex: 0,
            headVariant: None,
            isRight: false,
            timeSec: 0.0,
        })
        .expect("sameSkin rootB");
    assert_eq!(pixelAt(&resB, 50 + 3, 50 - 8), [10, 10, 255, 255], "different skinRoot must not read another root session");
}
