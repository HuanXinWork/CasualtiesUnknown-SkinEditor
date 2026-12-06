// 图层合并（向下合并 / 合并可见图层 / 拼合全部图层）与无损撤销/重做闭环单元测试。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::imageOps::{self, LayerTransform};
use crate::skinLoader::PartCategory;

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!(
            "spe_ml_{}_{}_{}_{}",
            tag,
            std::process::id(),
            nanos,
            seq
        ));
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn setupPart(tag: &str, w: u32, h: u32, baseRgba: [u8; 4]) -> (TempDir, CoreApi, String) {
    let tmp = TempDir::new(tag);
    let pngPath = tmp.path().join("s1").join("Head").join("experimentHead.png");
    fs::create_dir_all(pngPath.parent().unwrap()).unwrap();
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        px.extend_from_slice(&baseRgba);
    }
    imageOps::savePng(&pngPath, w, h, &px).unwrap();

    let api = CoreApi::new();
    let loaded = api
        .loadPartImage(LoadPartParams {
            skinRoot: tmp.path().to_string_lossy().into_owned(),
            skinName: "s1".into(),
            category: PartCategory::Head,
            partName: "experimentHead".into(),
        })
        .unwrap();
    (tmp, api, loaded.partId)
}

fn paintPixel(api: &CoreApi, partId: &str, cx: i32, cy: i32, color: [u8; 4]) {
    api.applyBrush(BrushParams {
        partId: partId.into(),
        cx,
        cy,
        brushSize: 1,
        color,
        symmetry: None,
    })
    .unwrap();
}

fn pxAt(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn mergeDownTranslucentMatchesFlattenPixelForPixel() {
    let (_tmp, api, partId) = setupPart("down_alpha", 4, 4, [200, 40, 20, 220]);
    let snap = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let bottomId = snap.layers[0].id.clone();
    let bottomName = snap.layers[0].name.clone();
    let topId = snap.layers[1].id.clone();

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 1,
    })
    .unwrap();
    paintPixel(&api, &partId, 1, 1, [20, 180, 240, 200]);
    paintPixel(&api, &partId, 2, 2, [0, 255, 80, 140]);

    // 两层均设半透明，验证 mergeLayersPixels 与 flatten 的 straight-alpha 合成逐像素一致。
    api.setLayerOpacity(LayerOpacityParams {
        partId: partId.clone(),
        layerId: bottomId.clone(),
        opacity: 128,
    })
    .unwrap();
    api.setLayerOpacity(LayerOpacityParams {
        partId: partId.clone(),
        layerId: topId,
        opacity: 180,
    })
    .unwrap();

    let flattenBefore = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;

    let mergedSnap = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: None,
        })
        .unwrap();

    assert_eq!(mergedSnap.layers.len(), 1);
    assert_eq!(mergedSnap.activeLayerIndex, 0);
    assert_eq!(mergedSnap.layers[0].id, bottomId);
    assert_eq!(mergedSnap.layers[0].name, bottomName);
    assert!(mergedSnap.layers[0].visible);
    assert_eq!(mergedSnap.layers[0].opacity, 255);

    let flattenAfter = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;
    assert_eq!(flattenAfter, flattenBefore);
}

#[test]
fn mergeDownBoundaryChecksAndExplicitLayerId() {
    let (_tmp, api, partId) = setupPart("down_bounds", 4, 4, [10, 20, 30, 255]);

    // 单层拒绝
    let errSingle = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: None,
        })
        .unwrap_err();
    assert_eq!(errSingle.code, "cannot_merge_layers");

    // 建到 3 层：[L0, L1, L2]，当前激活仍在 L0（底层）
    let s2 = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let s3 = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let l0 = s3.layers[0].id.clone();
    let l1 = s3.layers[1].id.clone();
    let l2 = s3.layers[2].id.clone();
    assert_eq!(s2.activeLayerIndex, 0);

    // 底层拒绝
    let errBottom = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: None,
        })
        .unwrap_err();
    assert_eq!(errBottom.code, "cannot_merge_bottom_layer");

    // 未知 layerId 拒绝
    let errNotFound = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: Some("missing_layer".into()),
        })
        .unwrap_err();
    assert_eq!(errNotFound.code, "layer_not_found");

    // 上层隐藏拒绝
    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l2.clone(),
        visible: false,
    })
    .unwrap();
    let errUpperHidden = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: Some(l2.clone()),
        })
        .unwrap_err();
    assert_eq!(errUpperHidden.code, "cannot_merge_hidden_layer");
    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l2.clone(),
        visible: true,
    })
    .unwrap();

    // 下层隐藏拒绝
    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l1.clone(),
        visible: false,
    })
    .unwrap();
    let errLowerHidden = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: Some(l2.clone()),
        })
        .unwrap_err();
    assert_eq!(errLowerHidden.code, "cannot_merge_hidden_layer");
    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l1.clone(),
        visible: true,
    })
    .unwrap();

    // 显式传 layerId 合并非激活层（当前激活 L0，但合并 L2 -> L1）
    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 2,
    })
    .unwrap();
    paintPixel(&api, &partId, 3, 0, [255, 0, 128, 255]);
    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 0,
    })
    .unwrap();

    let res = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: Some(l2),
        })
        .unwrap();
    assert_eq!(res.layers.len(), 2);
    assert_eq!(res.layers[0].id, l0);
    assert_eq!(res.layers[1].id, l1);
    assert_eq!(res.activeLayerIndex, 1);
    let flat = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;
    assert_eq!(pxAt(&flat, 4, 3, 0), [255, 0, 128, 255]);
}

#[test]
fn mergeDownBakesUncommittedTransformWysiwyg() {
    let (_tmp, api, partId) = setupPart("down_tf", 4, 4, [0, 0, 0, 0]);
    let snap = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let topId = snap.layers[1].id.clone();

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 1,
    })
    .unwrap();
    paintPixel(&api, &partId, 0, 0, [250, 10, 10, 255]);

    // 给上层挂水平翻转的未烘焙预览变换，(0, 0) 应视觉落在 (3, 0)。
    api.setLayerTransform(SetLayerTransformParams {
        partId: partId.clone(),
        layerId: topId,
        transform: Some(LayerTransform {
            flipX: true,
            flipY: false,
            scaleX: 1.0,
            scaleY: 1.0,
            rotationDeg: 0.0,
        }),
    })
    .unwrap();

    let flattenBefore = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;
    assert_eq!(pxAt(&flattenBefore, 4, 3, 0), [250, 10, 10, 255]);
    assert_eq!(pxAt(&flattenBefore, 4, 0, 0), [0, 0, 0, 0]);

    api.mergeLayers(MergeLayersParams {
        partId: partId.clone(),
        mode: MergeLayersMode::Down,
        layerId: None,
    })
    .unwrap();

    let flattenAfter = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;
    assert_eq!(flattenAfter, flattenBefore);

    // 验证合并后 transform 已清除且像素已落盘级烘焙（flattenPersisted 也一致）。
    let sessions = api.sessions.lock().unwrap();
    let sess = sessions.get(&partId).unwrap();
    assert!(sess.state.layers.iter().all(|l| l.transform.is_none()));
    assert_eq!(imageOps::flattenPersisted(&sess.state), flattenBefore);
}

#[test]
fn mergeVisiblePreservesHiddenLayersOrderAndPixels() {
    let (_tmp, api, partId) = setupPart("vis_order", 4, 4, [10, 10, 10, 255]);
    api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let snap = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    // 4 层：[L0(隐藏), L1(可见), L2(隐藏), L3(可见)]
    let (l0, l1, l2, l3) = (
        snap.layers[0].id.clone(),
        snap.layers[1].id.clone(),
        snap.layers[2].id.clone(),
        snap.layers[3].id.clone(),
    );

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 1,
    })
    .unwrap();
    paintPixel(&api, &partId, 0, 0, [200, 0, 0, 255]);

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 2,
    })
    .unwrap();
    paintPixel(&api, &partId, 1, 1, [0, 200, 0, 255]);

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 3,
    })
    .unwrap();
    paintPixel(&api, &partId, 2, 2, [0, 0, 200, 255]);

    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l0.clone(),
        visible: false,
    })
    .unwrap();
    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l2.clone(),
        visible: false,
    })
    .unwrap();

    // 记录两个隐藏层原始像素与合并前可见合成结果
    let (h0PixelsBefore, h2PixelsBefore) = {
        let sessions = api.sessions.lock().unwrap();
        let sess = sessions.get(&partId).unwrap();
        (
            sess.state.layers[0].pixels.clone(),
            sess.state.layers[2].pixels.clone(),
        )
    };
    let flattenBefore = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;

    let merged = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Visible,
            layerId: None,
        })
        .unwrap();

    // 期望结构：[L0(隐藏), L1(合并结果, active), L2(隐藏)]，L3 被并入 L1
    assert_eq!(merged.layers.len(), 3);
    assert_eq!(merged.layers[0].id, l0);
    assert!(!merged.layers[0].visible);
    assert_eq!(merged.layers[1].id, l1);
    assert!(merged.layers[1].visible);
    assert_eq!(merged.layers[1].opacity, 255);
    assert_eq!(merged.layers[2].id, l2);
    assert!(!merged.layers[2].visible);
    assert_eq!(merged.activeLayerIndex, 1);
    let _ = l3;

    let flattenAfter = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;
    assert_eq!(flattenAfter, flattenBefore);

    {
        let sessions = api.sessions.lock().unwrap();
        let sess = sessions.get(&partId).unwrap();
        assert_eq!(sess.state.layers[0].pixels, h0PixelsBefore);
        assert_eq!(sess.state.layers[2].pixels, h2PixelsBefore);
    }

    // 此时仅剩 1 个可见层，再次合并可见图层应拒绝
    let err = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Visible,
            layerId: None,
        })
        .unwrap_err();
    assert_eq!(err.code, "cannot_merge_layers");
}

#[test]
fn mergeAllFlattensAndHandlesAllHiddenFallback() {
    let (_tmp, api, partId) = setupPart("all_flatten", 4, 4, [30, 60, 90, 255]);
    api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let snap = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let l0 = snap.layers[0].id.clone();
    let l0Name = snap.layers[0].name.clone();
    let l1 = snap.layers[1].id.clone();

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 1,
    })
    .unwrap();
    paintPixel(&api, &partId, 0, 0, [255, 0, 0, 255]);
    api.setLayerVisibility(LayerVisibilityParams {
        partId: partId.clone(),
        layerId: l1,
        visible: false,
    })
    .unwrap();

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 2,
    })
    .unwrap();
    paintPixel(&api, &partId, 1, 1, [0, 255, 0, 255]);

    let flattenBefore = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;

    let res = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::All,
            layerId: None,
        })
        .unwrap();
    assert_eq!(res.layers.len(), 1);
    assert_eq!(res.activeLayerIndex, 0);
    assert_eq!(res.layers[0].id, l0);
    assert_eq!(res.layers[0].name, l0Name);
    assert!(res.layers[0].visible);
    assert_eq!(res.layers[0].opacity, 255);
    assert_eq!(
        api.getFlatten(PartIdParams {
            partId: partId.clone()
        })
        .unwrap()
        .pixels,
        flattenBefore
    );

    // 再测试全隐藏层拼合兜底：得到 1 张全透明层
    let snap2 = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    for layer in &snap2.layers {
        api.setLayerVisibility(LayerVisibilityParams {
            partId: partId.clone(),
            layerId: layer.id.clone(),
            visible: false,
        })
        .unwrap();
    }
    let allHiddenRes = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::All,
            layerId: None,
        })
        .unwrap();
    assert_eq!(allHiddenRes.layers.len(), 1);
    assert!(allHiddenRes.layers[0].visible);
    let flatTransparent = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;
    assert_eq!(flatTransparent, vec![0u8; 4 * 4 * 4]);
}

#[test]
fn mergeUndoRedoAndChainedResizeCanvasLoop() {
    let (_tmp, api, partId) = setupPart("undo_redo", 4, 4, [50, 60, 70, 255]);
    let snap = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let l0 = snap.layers[0].id.clone();
    let l1 = snap.layers[1].id.clone();

    api.setActiveLayer(SetActiveLayerParams {
        partId: partId.clone(),
        layerIndex: 1,
    })
    .unwrap();
    paintPixel(&api, &partId, 1, 2, [240, 20, 100, 200]);
    api.setLayerOpacity(LayerOpacityParams {
        partId: partId.clone(),
        layerId: l0.clone(),
        opacity: 160,
    })
    .unwrap();
    api.setLayerOpacity(LayerOpacityParams {
        partId: partId.clone(),
        layerId: l1.clone(),
        opacity: 200,
    })
    .unwrap();

    // 记录合并前完整状态（含像素与元数据）
    let beforeLayersPx = {
        let sessions = api.sessions.lock().unwrap();
        let sess = sessions.get(&partId).unwrap();
        sess.state
            .layers
            .iter()
            .map(|l| {
                (
                    l.id.clone(),
                    l.name.clone(),
                    l.visible,
                    l.opacity,
                    l.pixels.clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    let flattenBeforeMerge = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap()
        .pixels;

    // 1) 合并（Down）
    let afterMergeSnap = api
        .mergeLayers(MergeLayersParams {
            partId: partId.clone(),
            mode: MergeLayersMode::Down,
            layerId: None,
        })
        .unwrap();
    assert_eq!(afterMergeSnap.layers.len(), 1);
    assert_eq!(afterMergeSnap.activeLayerIndex, 0);

    // 2) Undo 合并 -> 完整恢复 2 层、名称/opacity/pixels/activeLayerIndex
    let undoDiff = api
        .undo(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(undoDiff.layersChanged, Some(true));
    assert_eq!(undoDiff.width, 4);
    assert_eq!(undoDiff.height, 4);
    let restoredSnap = api
        .getLayers(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(restoredSnap.layers.len(), 2);
    assert_eq!(restoredSnap.activeLayerIndex, 1);
    {
        let sessions = api.sessions.lock().unwrap();
        let sess = sessions.get(&partId).unwrap();
        let actual = sess
            .state
            .layers
            .iter()
            .map(|l| (l.id.clone(), l.name.clone(), l.visible, l.opacity, l.pixels.clone()))
            .collect::<Vec<_>>();
        assert_eq!(actual, beforeLayersPx);
    }

    // 3) Redo 合并 -> 再次回到单层合并状态
    let redoDiff = api
        .redo(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(redoDiff.layersChanged, Some(true));
    let reMergedSnap = api
        .getLayers(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(reMergedSnap.layers.len(), 1);
    assert_eq!(reMergedSnap.activeLayerIndex, 0);
    assert_eq!(
        api.getFlatten(PartIdParams {
            partId: partId.clone()
        })
        .unwrap()
        .pixels,
        flattenBeforeMerge
    );

    // 4) 再做一次 resizeCanvas（4x4 -> 6x6），验证「合并 -> resizeCanvas -> undo(尺寸) -> undo(合并)」连续闭环
    let resized = api
        .resizeCanvas(ResizeCanvasParams {
            partId: partId.clone(),
            width: 6,
            height: 6,
            offsetX: 1,
            offsetY: 1,
            syncBaseSize: false,
        })
        .unwrap();
    assert_eq!((resized.width, resized.height), (6, 6));

    // 第一次 undo：回尺寸 4x4，仍为合并后单层
    let undoResize = api
        .undo(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(undoResize.resized, Some(true));
    assert_eq!(undoResize.canvasWidth, Some(4));
    assert_eq!(undoResize.canvasHeight, Some(4));
    let flatAfterUndoResize = api
        .getFlatten(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(
        (flatAfterUndoResize.width, flatAfterUndoResize.height),
        (4, 4)
    );
    assert_eq!(flatAfterUndoResize.pixels, flattenBeforeMerge);

    // 第二次 undo：回合并前 2 层
    let undoMergeAgain = api
        .undo(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(undoMergeAgain.layersChanged, Some(true));
    let layersAfterDoubleUndo = api
        .getLayers(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap();
    assert_eq!(layersAfterDoubleUndo.layers.len(), 2);
    assert_eq!(layersAfterDoubleUndo.activeLayerIndex, 1);
    assert_eq!(layersAfterDoubleUndo.layers[0].opacity, 160);
    assert_eq!(layersAfterDoubleUndo.layers[1].opacity, 200);
}

#[test]
fn removeLayerDropsReferencingMergeHistorySoUndoDoesNotResurrect() {
    let (_tmp, api, partId) = setupPart("drop_merge_hist", 4, 4, [10, 20, 30, 255]);
    api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let snap = api.addLayer(AddLayerParams { partId: partId.clone() }).unwrap();
    let l1 = snap.layers[1].id.clone();
    let l2 = snap.layers[2].id.clone();

    // 合并 L2 到 L1，生成包含 L1/L2 的 LayersState 历史记录
    api.mergeLayers(MergeLayersParams {
        partId: partId.clone(),
        mode: MergeLayersMode::Down,
        layerId: Some(l2),
    })
    .unwrap();

    // 永久删除合并后的 L1；关联该层的合并历史应被清空，不能通过 undo 复活 L1/L2
    api.removeLayer(RemoveLayerParams {
        partId: partId.clone(),
        layerId: l1,
    })
    .unwrap();
    let err = api
        .undo(PartIdParams {
            partId: partId.clone(),
        })
        .unwrap_err();
    assert_eq!(err.code, "nothing_to_undo");
}
