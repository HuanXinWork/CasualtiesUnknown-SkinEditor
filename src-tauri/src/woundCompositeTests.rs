// 医疗面板组合直绘引擎、双向缓存一致性与 23 项扩展接口单元测试。
#![allow(non_snake_case)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;

use crate::apiLayer::{
    ApiLayer, BrushParams, CoreApi, LoadPartParams, PartIdParams, SavePartParams,
};
use crate::dialogue::{
    DialogueEntryScope, DialogueHeaderSettings, DialogueMergeMode, DialogueScopeQuery,
};
use crate::imageOps;
use crate::menuPortrait::{MenuPortraitConfig, MenuTextureSlot};
use crate::skinLoader::PartCategory;
use crate::tauriCommandsExt::{
    execGenerateMenuPortraits, execGenerateWoundViewAssets, execLoadMenuPortraitConfig,
    execLoadMenuSlotPreview, execLoadWoundViewConfig, execProbeMenuSlots,
    execQueryDialogueSummary, execResetWoundViewToExp, execSaveDialogueEntry,
    execSaveDialogueHeader, execSaveMenuPortraitConfig, execSaveWoundViewConfig,
    execSuggestWoundPanelColors, GenerateMenuPortraitsParams, GenerateWoundViewAssetsParams,
    LoadMenuSlotPreviewParams, QueryDialogueSummaryParams, SaveDialogueEntryParams,
    SaveDialogueHeaderParams, SaveMenuPortraitConfigParams, SaveWoundViewConfigParams,
    SkinTargetParams, WoundCompositeTargetParams,
};
use crate::woundComposite::{
    slotTopLeft, WoundBufferPatch, WoundChannel, WoundPaintRequest, WoundPaintTool, WoundPoint,
    COMP_CX, COMP_CY, COMP_H, COMP_W, MAX_UNDO_STEPS, OVERLAY_DISFIGURED, OVERLAY_EYE_GONE,
};
use crate::woundView::{WoundViewConfig, WOUND_LAYOUT};

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "spe_wc_{}_{}_{}",
            tag,
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn rootStr(&self) -> String {
        self.0.to_string_lossy().to_string()
    }

    fn createEmptySkin(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn decodePatch(patch: &WoundBufferPatch) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(&patch.rgbaB64)
        .expect("decode rgbaB64")
}

fn findPatch<'a>(buffers: &'a [WoundBufferPatch], key: &str) -> &'a WoundBufferPatch {
    buffers
        .iter()
        .find(|b| b.key == key)
        .unwrap_or_else(|| panic!("buffer patch '{}' not found", key))
}

fn pixelAt(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let off = ((y as usize) * (w as usize) + (x as usize)) * 4;
    [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
}

fn writeSolidPng(path: &Path, w: u32, h: u32, rgba: [u8; 4]) {
    let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
    for chunk in px.chunks_exact_mut(4) {
        chunk.copy_from_slice(&rgba);
    }
    imageOps::savePng(path, w, h, &px).unwrap();
}

fn paintReq(
    tool: WoundPaintTool,
    channel: WoundChannel,
    points: Vec<WoundPoint>,
    color: [u8; 4],
    radius: u32,
    lockedPart: Option<&str>,
    mirror: bool,
) -> WoundPaintRequest {
    WoundPaintRequest {
        tool,
        channel,
        points,
        color,
        radius,
        hardness: (tool == WoundPaintTool::SoftBrush).then_some(64),
        lockedPart: lockedPart.map(str::to_string),
        mirror,
        symmetry: None,
    }
}

#[test]
fn loadFallbacksAndPriorityAndCamelCaseJsonContract() {
    let tmp = TempRoot::new("load");
    let skinDir = tmp.createEmptySkin("oc");
    let api = CoreApi::new();

    // 空皮肤全部回退内置 exp/WoundView 模板：9*2 + 2 叠加 = 20 张缓冲，无脏文件。
    let resp = api.woundComposite.load(&api, &tmp.rootStr(), "oc", None).unwrap();
    assert_eq!(resp.sessionKey, "oc::common");
    assert_eq!((resp.canvasWidth, resp.canvasHeight), (COMP_W, COMP_H));
    assert_eq!((resp.centerX, resp.centerY), (COMP_CX, COMP_CY));
    assert_eq!(resp.parts.len(), 9);
    assert_eq!(resp.buffers.len(), 20);
    assert!(resp.dirtyFiles.is_empty() && !resp.canUndo && !resp.canRedo);

    let val = serde_json::to_value(&resp).unwrap();
    for key in [
        "sessionKey", "canvasWidth", "canvasHeight", "centerX", "centerY", "parts", "buffers",
        "dirtyFiles", "canUndo", "canRedo", "hitPart", "hitLocalX", "hitLocalY",
    ] {
        assert!(val.get(key).is_some(), "missing response key {}", key);
    }
    for key in [
        "id", "midName", "outName", "width", "height", "baseW", "baseH", "expandW", "expandH",
        "expanded", "cx", "cy", "paired", "zOrder", "colored",
    ] {
        assert!(val["parts"][0].get(key).is_some(), "missing part key {}", key);
    }

    // 磁盘物种目录优先于根目录；内存正在编辑的单件会话优先于磁盘。
    writeSolidPng(&skinDir.join("WoundView/headMiddle.png"), 46, 45, [10, 20, 30, 255]);
    writeSolidPng(&skinDir.join("WoundView/Milky/headMiddle.png"), 46, 45, [40, 50, 60, 255]);
    let milkyResp = api.woundComposite.load(&api, &tmp.rootStr(), "oc", Some("Milky")).unwrap();
    assert_eq!(milkyResp.sessionKey, "oc::Milky");
    let headBuf = decodePatch(findPatch(&milkyResp.buffers, "headMiddle"));
    assert_eq!(pixelAt(&headBuf, 46, 0, 0), [40, 50, 60, 255]);
    assert!(findPatch(&milkyResp.buffers, "headMiddle").colored);

    let loadedPart = api
        .loadPartImage(LoadPartParams {
            skinRoot: tmp.rootStr(),
            skinName: "oc".into(),
            category: PartCategory::WoundView,
            partName: "Milky/headMiddle".into(),
        })
        .unwrap();
    api.applyBrush(BrushParams {
        partId: loadedPart.partId,
        cx: 2,
        cy: 3,
        brushSize: 1,
        color: [200, 10, 250, 255],
        symmetry: None,
    })
    .unwrap();

    let refreshed = api.woundComposite.load(&api, &tmp.rootStr(), "oc", Some("Milky")).unwrap();
    let headBuf2 = decodePatch(findPatch(&refreshed.buffers, "headMiddle"));
    assert_eq!(pixelAt(&headBuf2, 46, 2, 3), [200, 10, 250, 255]);
}

#[test]
fn crossPartBresenhamPaintLockedPartOverlaysAndSoftBrush() {
    let tmp = TempRoot::new("cross");
    let _skinDir = tmp.createEmptySkin("s1");
    let api = CoreApi::new();
    api.woundComposite.load(&api, &tmp.rootStr(), "s1", None).unwrap();

    let arm = WOUND_LAYOUT.iter().find(|p| p.id == "arm").unwrap();
    let forearm = WOUND_LAYOUT.iter().find(|p| p.id == "forearm").unwrap();
    let pArm = WoundPoint { x: (COMP_CX + arm.cx).round() as i32, y: (COMP_CY + arm.cy).round() as i32 };
    let pForearm = WoundPoint { x: (COMP_CX + forearm.cx).round() as i32, y: (COMP_CY + forearm.cy).round() as i32 };

    // 跨部位连线：仅返回变更的 armMiddle + forearmMiddle。
    let resp = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s1", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![pArm, pForearm], [255, 0, 128, 255], 1, None, true,
        ))
        .unwrap();
    let keys: Vec<&str> = resp.buffers.iter().map(|b| b.key.as_str()).collect();
    assert_eq!(keys, vec!["armMiddle", "forearmMiddle"]);
    assert_eq!(resp.hitPart.as_deref(), Some("forearm"));
    assert!(resp.canUndo);

    // 锁定 `arm` 后仅修改 `armMiddle`。
    let locked = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s1", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![pArm, pForearm], [0, 255, 0, 255], 1, Some("arm"), true,
        ))
        .unwrap();
    assert_eq!(locked.buffers.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(), vec!["armMiddle"]);

    // 头部叠加层直接命中对应键，不受 lockedPart 阻挡。
    let head = WOUND_LAYOUT.iter().find(|p| p.id == "head").unwrap();
    let headCenter = WoundPoint { x: (COMP_CX + head.cx).round() as i32, y: (COMP_CY + head.cy).round() as i32 };
    let disf = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s1", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Disfigured, vec![headCenter], [255, 20, 20, 255], 1, Some("arm"), true,
        ))
        .unwrap();
    assert_eq!(disf.hitPart.as_deref(), Some(OVERLAY_DISFIGURED));
    assert_eq!(disf.buffers[0].key, OVERLAY_DISFIGURED);

    let eye = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s1", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Eyegone, vec![headCenter], [10, 200, 255, 255], 1, None, true,
        ))
        .unwrap();
    assert_eq!(eye.hitPart.as_deref(), Some(OVERLAY_EYE_GONE));
    assert_eq!(eye.buffers[0].key, OVERLAY_EYE_GONE);

    // 柔笔单笔内重复经过同一像素不叠加变深。
    api.woundComposite.beginStroke(&api, &tmp.rootStr(), "s1", None).unwrap();
    let p1 = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s1", None, paintReq(
            WoundPaintTool::SoftBrush, WoundChannel::Middle, vec![headCenter], [255, 0, 0, 128], 5, None, true,
        ))
        .unwrap();
    assert!(!decodePatch(findPatch(&p1.buffers, "headMiddle")).is_empty());
    let p2 = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s1", None, paintReq(
            WoundPaintTool::SoftBrush, WoundChannel::Middle, vec![headCenter], [255, 0, 0, 128], 5, None, true,
        ))
        .unwrap();
    assert!(p2.buffers.is_empty(), "同笔同坐标柔笔不应重复叠深");
    assert!(api.woundComposite.endStroke(&api, &tmp.rootStr(), "s1", None).unwrap().canUndo);
}

#[test]
fn pairedLimbMirrorFlipAndIndependentRightVariantWithUndoRedo() {
    let tmp = TempRoot::new("mirror");
    let _skinDir = tmp.createEmptySkin("s2");
    let api = CoreApi::new();
    api.woundComposite.load(&api, &tmp.rootStr(), "s2", None).unwrap();

    let arm = WOUND_LAYOUT.iter().find(|p| p.id == "arm").unwrap();
    let (rightX, rightY) = slotTopLeft(-arm.cx, arm.cy, arm.baseW, arm.baseH);
    let (dx, dy) = (4u32, 5u32);
    let expectedLx = arm.baseW - 1 - dx;

    // mirror=true 绘制右侧上臂，水平翻转写入共用 `armMiddle`。
    let mResp = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s2", None, paintReq(
            WoundPaintTool::Brush,
            WoundChannel::Middle,
            vec![WoundPoint { x: rightX + dx as i32, y: rightY + dy as i32 }],
            [12, 34, 56, 255],
            1,
            None,
            true,
        ))
        .unwrap();
    assert_eq!((mResp.hitLocalX, mResp.hitLocalY), (Some(expectedLx), Some(dy)));
    assert_eq!(mResp.buffers[0].key, "armMiddle");
    assert_eq!(pixelAt(&decodePatch(&mResp.buffers[0]), arm.baseW, expectedLx, dy), [12, 34, 56, 255]);

    // mirror=false 绘制右侧上臂，首次修改克隆生成独立 `armMiddleR`。
    let rResp = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s2", None, paintReq(
            WoundPaintTool::Brush,
            WoundChannel::Middle,
            vec![WoundPoint { x: rightX + 6, y: rightY + 6 }],
            [222, 111, 44, 255],
            1,
            None,
            false,
        ))
        .unwrap();
    assert_eq!(rResp.buffers[0].key, "armMiddleR");
    let armRPx = decodePatch(&rResp.buffers[0]);
    assert_eq!(pixelAt(&armRPx, arm.baseW, expectedLx, dy), [12, 34, 56, 255]);
    assert_eq!(pixelAt(&armRPx, arm.baseW, arm.baseW - 1 - 6, 6), [222, 111, 44, 255]);
    assert!(rResp.dirtyFiles.contains(&"armMiddleR".to_string()));

    // 撤销删除新建的 `armMiddleR` 发回 0×0 补丁，重做恢复。
    let undone = api.woundComposite.undo(&api, &tmp.rootStr(), "s2", None).unwrap();
    let rm = findPatch(&undone.buffers, "armMiddleR");
    assert_eq!((rm.width, rm.height), (0, 0));
    assert!(!undone.dirtyFiles.contains(&"armMiddleR".to_string()));

    let redone = api.woundComposite.redo(&api, &tmp.rootStr(), "s2", None).unwrap();
    let rs = findPatch(&redone.buffers, "armMiddleR");
    assert_eq!((rs.width, rs.height), (arm.baseW, arm.baseH));
    assert!(redone.dirtyFiles.contains(&"armMiddleR".to_string()));
}

#[test]
fn coreBoxPriorityBeatsExpandedOpaqueAndZOrderBreaksTies() {
    let tmp = TempRoot::new("priority");
    let skinDir = tmp.createEmptySkin("s3");
    writeSolidPng(&skinDir.join("WoundView/armMiddle.png"), 36, 21, [0, 0, 0, 0]);
    writeSolidPng(&skinDir.join("WoundView/thoraxMiddle.png"), 38, 33, [255, 255, 255, 255]);
    writeSolidPng(&skinDir.join("WoundView/headMiddle.png"), 46, 45, [0, 0, 0, 0]);

    let api = CoreApi::new();
    api.woundComposite.load(&api, &tmp.rootStr(), "s3", None).unwrap();
    api.woundComposite.expandPart(&api, &tmp.rootStr(), "s3", None, "thorax", true).unwrap();
    api.woundComposite.expandPart(&api, &tmp.rootStr(), "s3", None, "head", true).unwrap();

    // arm 核心框内即使透明，优先级仍高于扩边后的 thorax。
    let arm = WOUND_LAYOUT.iter().find(|p| p.id == "arm").unwrap();
    let (armX, armY) = slotTopLeft(arm.cx, arm.cy, arm.baseW, arm.baseH);
    let hitArm = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s3", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![WoundPoint { x: armX + 2, y: armY + 2 }], [90, 180, 255, 255], 1, None, true,
        ))
        .unwrap();
    assert_eq!(hitArm.hitPart.as_deref(), Some("arm"));

    // 非核心扩边重叠区：两者皆透明时 zOrder 较高的 head(30 > 10) 获胜。
    let hitZ = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s3", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![WoundPoint { x: 102, y: 50 }], [200, 100, 50, 255], 1, None, true,
        ))
        .unwrap();
    assert_eq!(hitZ.hitPart.as_deref(), Some("head"));

    // 另一非核心重叠点：thorax 先上不透明色后，非透明优先级高于 head 的 zOrder。
    let pt2 = WoundPoint { x: 104, y: 52 };
    api.woundComposite
        .paint(&api, &tmp.rootStr(), "s3", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![pt2], [255, 255, 255, 255], 1, Some("thorax"), true,
        ))
        .unwrap();
    let hitOpaque = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s3", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![pt2], [10, 20, 200, 255], 1, None, true,
        ))
        .unwrap();
    assert_eq!(hitOpaque.hitPart.as_deref(), Some("thorax"));
}

#[test]
fn manualExpandRestoreAndGenerateOutlineAndFill() {
    let tmp = TempRoot::new("expand");
    let skinDir = tmp.createEmptySkin("s4");
    let mut headPx = vec![0u8; 46 * 45 * 4];
    let markOff = (22 * 46 + 23) * 4;
    headPx[markOff..markOff + 4].copy_from_slice(&[255, 0, 0, 255]);
    imageOps::savePng(&skinDir.join("WoundView/headMiddle.png"), 46, 45, &headPx).unwrap();
    writeSolidPng(&skinDir.join("WoundView/headoutline.png"), 46, 45, [0, 0, 0, 0]);

    let api = CoreApi::new();
    api.woundComposite.load(&api, &tmp.rootStr(), "s4", None).unwrap();
    assert_eq!(
        api.woundComposite.expandPart(&api, &tmp.rootStr(), "s4", None, "arm", true).unwrap_err().code,
        "not_expandable"
    );

    let exp = api.woundComposite.expandPart(&api, &tmp.rootStr(), "s4", None, "head", true).unwrap();
    let headSt = exp.parts.iter().find(|p| p.id == "head").unwrap();
    assert!(headSt.expanded && (headSt.width, headSt.height) == (66, 69));
    assert_eq!(pixelAt(&decodePatch(findPatch(&exp.buffers, "headMiddle")), 66, 33, 34), [255, 0, 0, 255]);
    assert_eq!(findPatch(&exp.buffers, "headoutline").width, 66);

    let restored = api.woundComposite.expandPart(&api, &tmp.rootStr(), "s4", None, "head", false).unwrap();
    assert!(!restored.parts.iter().find(|p| p.id == "head").unwrap().expanded);
    assert_eq!(pixelAt(&decodePatch(findPatch(&restored.buffers, "headMiddle")), 46, 23, 22), [255, 0, 0, 255]);

    // 创建 armMiddleR 后由内填充生成外框，应同步生成 headoutline 与 armOutlineR。
    let arm = WOUND_LAYOUT.iter().find(|p| p.id == "arm").unwrap();
    let (rx, ry) = slotTopLeft(-arm.cx, arm.cy, arm.baseW, arm.baseH);
    api.woundComposite
        .paint(&api, &tmp.rootStr(), "s4", None, paintReq(
            WoundPaintTool::Brush, WoundChannel::Middle, vec![WoundPoint { x: rx + 10, y: ry + 10 }], [0, 200, 100, 255], 3, None, false,
        ))
        .unwrap();

    let gen = api
        .woundComposite
        .generateOutline(&api, &tmp.rootStr(), "s4", None, Some(&["head".into(), "arm".into()]), false)
        .unwrap();
    let headOut = decodePatch(findPatch(&gen.buffers, "headoutline"));
    assert_eq!(pixelAt(&headOut, 46, 23, 22), [0, 0, 0, 0]);
    assert_eq!(pixelAt(&headOut, 46, 25, 23), [255, 255, 255, 255]);
    assert_eq!(pixelAt(&headOut, 46, 26, 22), [0, 0, 0, 0]);
    assert!(gen.buffers.iter().any(|b| b.key == "armOutlineR"));

    let head = WOUND_LAYOUT.iter().find(|p| p.id == "head").unwrap();
    let (hx, hy) = slotTopLeft(head.cx, head.cy, head.baseW, head.baseH);
    let filled = api
        .woundComposite
        .paint(&api, &tmp.rootStr(), "s4", None, paintReq(
            WoundPaintTool::Fill, WoundChannel::Middle, vec![WoundPoint { x: hx + 1, y: hy + 1 }], [10, 20, 30, 255], 1, Some("head"), true,
        ))
        .unwrap();
    let fillMid = decodePatch(findPatch(&filled.buffers, "headMiddle"));
    assert_eq!(pixelAt(&fillMid, 46, 0, 0), [10, 20, 30, 255]);
    assert_eq!(pixelAt(&fillMid, 46, 23, 22), [255, 0, 0, 255]);
}

#[test]
fn undoLimit50StepsAndBidirectionalCacheInvalidation() {
    let tmp = TempRoot::new("undo");
    let skinDir = tmp.createEmptySkin("s5");
    let api = CoreApi::new();
    api.woundComposite.load(&api, &tmp.rootStr(), "s5", None).unwrap();

    let head = WOUND_LAYOUT.iter().find(|p| p.id == "head").unwrap();
    let (hx, hy) = slotTopLeft(head.cx, head.cy, head.baseW, head.baseH);

    for i in 0..55u8 {
        api.woundComposite
            .paint(&api, &tmp.rootStr(), "s5", None, paintReq(
                WoundPaintTool::Brush, WoundChannel::Middle, vec![WoundPoint { x: hx + 5, y: hy + 5 }], [i, 100, 200, 255], 1, Some("head"), true,
            ))
            .unwrap();
    }
    for step in 0..MAX_UNDO_STEPS {
        let u = api.woundComposite.undo(&api, &tmp.rootStr(), "s5", None).unwrap();
        assert_eq!(u.buffers.len(), 1, "undo step {} should patch headMiddle", step);
    }
    let extra = api.woundComposite.undo(&api, &tmp.rootStr(), "s5", None).unwrap();
    assert!(!extra.canUndo && extra.buffers.is_empty());
    let r1 = api.woundComposite.redo(&api, &tmp.rootStr(), "s5", None).unwrap();
    assert!(r1.canUndo && r1.canRedo);

    // 组合保存应落盘并失效单件 WoundView 会话；保存后再撤销须重新标脏。
    writeSolidPng(&skinDir.join("WoundView/headMiddle.png"), 46, 45, [1, 2, 3, 255]);
    let single = api
        .loadPartImage(LoadPartParams {
            skinRoot: tmp.rootStr(),
            skinName: "s5".into(),
            category: PartCategory::WoundView,
            partName: "headMiddle".into(),
        })
        .unwrap();
    let saved = api.woundComposite.save(&api, &tmp.rootStr(), "s5", None).unwrap();
    assert_eq!(saved.savedFiles, vec!["WoundView/headMiddle.png"]);
    assert!(api.peekSessionImage(&single.partId).is_none());

    let undoAfterSave = api.woundComposite.undo(&api, &tmp.rootStr(), "s5", None).unwrap();
    assert!(undoAfterSave.dirtyFiles.contains(&"headMiddle".to_string()));
    let redoBack = api.woundComposite.redo(&api, &tmp.rootStr(), "s5", None).unwrap();
    assert!(redoBack.dirtyFiles.is_empty());

    // 单件 savePart 保存 WoundView 拆件后，组合缓存自动失效并重读新像素。
    let reloaded = api
        .loadPartImage(LoadPartParams {
            skinRoot: tmp.rootStr(),
            skinName: "s5".into(),
            category: PartCategory::WoundView,
            partName: "headMiddle".into(),
        })
        .unwrap();
    api.applyBrush(BrushParams {
        partId: reloaded.partId.clone(),
        cx: 1,
        cy: 1,
        brushSize: 1,
        color: [77, 88, 99, 255],
        symmetry: None,
    })
    .unwrap();
    api.savePart(SavePartParams {
        partId: reloaded.partId.clone(),
        targetPath: skinDir.join("WoundView/headMiddle.png").to_string_lossy().to_string(),
    })
    .unwrap();
    api.discardPart(PartIdParams { partId: reloaded.partId }).unwrap();

    let compAfter = api.woundComposite.load(&api, &tmp.rootStr(), "s5", None).unwrap();
    assert_eq!(pixelAt(&decodePatch(findPatch(&compAfter.buffers, "headMiddle")), 46, 1, 1), [77, 88, 99, 255]);
}

#[test]
fn extendedEndpointsConfigMenuPreviewDialogueAndAutoGen() {
    let tmp = TempRoot::new("ext");
    let skinDir = tmp.createEmptySkin("oc");
    writeSolidPng(&skinDir.join("Head/experimentHead.png"), 20, 20, [180, 120, 90, 255]);
    writeSolidPng(&skinDir.join("Body/experimentUpTorso.png"), 12, 16, [180, 120, 90, 255]);
    writeSolidPng(&skinDir.join("Menu/portrait.png"), 40, 20, [10, 20, 30, 255]);

    let api = CoreApi::new();
    let skinRoot = tmp.rootStr();

    let mut wvCfg = WoundViewConfig::default();
    wvCfg.panelColor = Some("#112233".into());
    assert_eq!(
        execSaveWoundViewConfig(SaveWoundViewConfigParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            config: wvCfg,
        })
        .unwrap()
        .panelColor
        .as_deref(),
        Some("#112233")
    );
    assert_eq!(
        execLoadWoundViewConfig(SkinTargetParams { skinRoot: skinRoot.clone(), skinName: "oc".into() })
            .unwrap()
            .panelColor
            .as_deref(),
        Some("#112233")
    );

    let mut mCfg = MenuPortraitConfig::default();
    mCfg.portraitScale = 1.5;
    assert_eq!(
        execSaveMenuPortraitConfig(SaveMenuPortraitConfigParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            config: mCfg,
        })
        .unwrap()
        .portraitScale,
        1.5
    );
    assert_eq!(
        execLoadMenuPortraitConfig(SkinTargetParams { skinRoot: skinRoot.clone(), skinName: "oc".into() })
            .unwrap()
            .portraitScale,
        1.5
    );

    let loadedMenuPart = api
        .loadPartImage(LoadPartParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            category: PartCategory::Menu,
            partName: "portrait".into(),
        })
        .unwrap();
    api.applyBrush(BrushParams {
        partId: loadedMenuPart.partId.clone(),
        cx: 0,
        cy: 0,
        brushSize: 1,
        color: [250, 200, 100, 255],
        symmetry: None,
    })
    .unwrap();

    let probes = execProbeMenuSlots(&api, WoundCompositeTargetParams {
        skinRoot: skinRoot.clone(),
        skinName: "oc".into(),
        species: None,
    })
    .unwrap();
    let pSlot = probes.iter().find(|p| p.slot == MenuTextureSlot::Portrait).unwrap();
    assert_eq!((pSlot.width, pSlot.height), (40, 20));

    let preview = execLoadMenuSlotPreview(&api, LoadMenuSlotPreviewParams {
        skinRoot: skinRoot.clone(),
        skinName: "oc".into(),
        species: None,
        slot: MenuTextureSlot::Portrait,
        maxDim: Some(20),
    })
    .unwrap();
    assert!(preview.exists && (preview.origWidth, preview.origHeight) == (40, 20) && (preview.width, preview.height) == (20, 10));
    let scaledPx = base64::engine::general_purpose::STANDARD.decode(&preview.rgbaB64).unwrap();
    assert_eq!(pixelAt(&scaledPx, 20, 0, 0), [250, 200, 100, 255]);

    let hdr = execSaveDialogueHeader(SaveDialogueHeaderParams {
        skinRoot: skinRoot.clone(),
        skinName: "oc".into(),
        settings: DialogueHeaderSettings {
            version: 1,
            mode: DialogueMergeMode::Append,
            textColor: "#2FE081".into(),
            fullMouthChars: "mnp".into(),
            underwaterChars: "blub".into(),
        },
    })
    .unwrap();
    assert_eq!(hdr.mode, DialogueMergeMode::Append);

    let dlgQuery = DialogueScopeQuery {
        scope: DialogueEntryScope::ByCharLocale,
        species: Some("Milky".into()),
        locale: Some("zh-CN".into()),
    };
    let savedEntry = execSaveDialogueEntry(SaveDialogueEntryParams {
        skinRoot: skinRoot.clone(),
        skinName: "oc".into(),
        query: dlgQuery.clone(),
        key: "bigpain".into(),
        lines: vec!["好疼！".into()],
    })
    .unwrap();
    assert!(savedEntry.saved && !savedEntry.removed);
    let summary = execQueryDialogueSummary(QueryDialogueSummaryParams {
        skinRoot: skinRoot.clone(),
        skinName: "oc".into(),
        query: dlgQuery.clone(),
    })
    .unwrap();
    assert_eq!(summary.customEntries, 1);
    let delEntry = execSaveDialogueEntry(SaveDialogueEntryParams {
        skinRoot: skinRoot.clone(),
        skinName: "oc".into(),
        query: dlgQuery,
        key: "bigpain".into(),
        lines: vec!["  ".into()],
    })
    .unwrap();
    assert!(delEntry.saved && delEntry.removed);

    assert!(
        execSuggestWoundPanelColors(WoundCompositeTargetParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            species: None,
        })
        .unwrap()
        .panelColor
        .starts_with('#')
    );
    assert_eq!(
        execResetWoundViewToExp(&api, WoundCompositeTargetParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            species: None,
        })
        .unwrap()
        .writtenFiles
        .len(),
        20
    );
    assert!(
        execGenerateWoundViewAssets(&api, GenerateWoundViewAssetsParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            species: None,
            overwriteExisting: true,
            updateColors: true,
        })
        .unwrap()
        .suggestedColors
        .is_some()
    );
    assert!(
        !execGenerateMenuPortraits(&api, GenerateMenuPortraitsParams {
            skinRoot,
            skinName: "oc".into(),
            species: None,
            poseSpecies: None,
            includeMenu: true,
            includeSelect: true,
            hiRes2x: false,
            overwriteExisting: true,
        })
        .unwrap()
        .writtenFiles
        .is_empty()
    );
    assert!(api.peekSessionImage(&loadedMenuPart.partId).is_none());
}
