// `WoundView` 与 `Menu` 两段式物种路径的加载/保存/sidecar 回归测试。
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

#[test]
fn woundViewAndMenuTwoSegmentLoadSaveSidecarAndRejectBody() {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "spe_apiTwoSeg_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let api = CoreApi::new();
    let skinRoot = root.to_string_lossy().to_string();
    let created = api
        .createPart(CreatePartParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            category: PartCategory::WoundView,
            fileName: "Experiment/headoutline".into(),
            width: 4,
            height: 4,
        })
        .expect("create two-segment WoundView part");
    assert_eq!(created.partName, "Experiment/headoutline");

    let loaded = api
        .loadPartImage(LoadPartParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            category: PartCategory::WoundView,
            partName: "Experiment/headoutline".into(),
        })
        .expect("load two-segment WoundView part");
    api.addLayer(AddLayerParams {
        partId: loaded.partId.clone(),
    })
    .expect("add layer");
    let targetPng = root
        .join("oc/WoundView/Experiment/headoutline.png")
        .to_string_lossy()
        .to_string();
    api.savePart(SavePartParams {
        partId: loaded.partId.clone(),
        targetPath: targetPng,
    })
    .expect("save two-segment part with sidecar");
    api.discardPart(PartIdParams {
        partId: loaded.partId,
    })
    .expect("discard");

    let reloaded = api
        .loadPartImage(LoadPartParams {
            skinRoot: skinRoot.clone(),
            skinName: "oc".into(),
            category: PartCategory::WoundView,
            partName: "Experiment/headoutline".into(),
        })
        .expect("reload from sidecar");
    let snap = api
        .getLayers(PartIdParams {
            partId: reloaded.partId,
        })
        .expect("get layers");
    assert_eq!(snap.layers.len(), 2);

    let bodyReject = api.loadPartImage(LoadPartParams {
        skinRoot,
        skinName: "oc".into(),
        category: PartCategory::Body,
        partName: "Experiment/headoutline".into(),
    });
    assert_eq!(bodyReject.unwrap_err().code, "invalid_name");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn exportSkinPackParamsDefaultsIncludeMenuTrue() {
    let parsed: ExportSkinPackParams =
        serde_json::from_str(r#"{"skinRoot":"a","zipPath":"b"}"#).unwrap();
    assert!(parsed.includeMenu);
    let explicitFalse: ExportSkinPackParams =
        serde_json::from_str(r#"{"skinRoot":"a","zipPath":"b","includeMenu":false}"#).unwrap();
    assert!(!explicitFalse.includeMenu);
}
