// `autoGen` 单元测试：验证调色板、医疗头胸剪影、6 姿态 FK 组装及主菜单/选角生成。

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{baseSizes, imageOps};

use super::*;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "skinEditor_autoGen_{}_{}_{}",
            tag,
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn writeSolidPng(path: &std::path::Path, w: u32, h: u32, rgba: [u8; 4]) {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        px.extend_from_slice(&rgba);
    }
    imageOps::savePng(path, w, h, &px).unwrap();
}

fn seedExpRoot(tag: &str) -> TempDir {
    let tmp = TempDir::new(tag);
    assert!(crate::ensureEmbeddedDefaultSkin(tmp.path()));
    tmp
}

#[test]
fn paletteRedFurSwitchesCritToYellowAndIgnoresTailAndZones() {
    let tmp = TempDir::new("palette_red");
    let skinDir = tmp.path().join("redFox");
    writeSolidPng(&skinDir.join("Head").join("experimentHead.png"), 20, 12, [220, 38, 42, 255]);
    writeSolidPng(&skinDir.join("Body").join("experimentUpTorso.png"), 12, 16, [210, 40, 44, 255]);
    // 尾巴、眼部、zones、Menu、WoundView 均不得污染 PrimaryFur 主毛色判断。
    writeSolidPng(&skinDir.join("Body").join("experimentTail.png"), 64, 24, [20, 110, 245, 255]);
    writeSolidPng(&skinDir.join("Head").join("experimentEyeOpen.png"), 20, 12, [30, 230, 60, 255]);
    writeSolidPng(&skinDir.join("Head").join("experimentHead.zones.png"), 20, 12, [10, 200, 240, 255]);
    writeSolidPng(&skinDir.join("Menu").join("experimentHead.png"), 32, 32, [20, 20, 240, 255]);
    writeSolidPng(&skinDir.join("WoundView").join("experimentHead.png"), 32, 32, [20, 240, 20, 255]);

    let pal = extractSkinPalette(&skinDir, None);
    assert!(pal.hasValidPalette);
    assert!(pal.primaryFur[0] > 0.75 && pal.primaryFur[1] < 0.25);

    let suggested = suggestPanelColors(&pal);
    assert!(suggested.hasValidPalette);
    assert_eq!(suggested.panelCritTextColor, "#FFDB40");
}

#[test]
fn paletteBlueFurKeepsDefaultCritAndEmptyFallsBackToVanillaGreen() {
    let tmp = TempDir::new("palette_blue");
    let blueSkin = tmp.path().join("blue");
    writeSolidPng(&blueSkin.join("Head").join("experimentHead.png"), 16, 12, [50, 130, 225, 255]);
    let pal = extractSkinPalette(&blueSkin, None);
    assert!(pal.hasValidPalette);
    let colors = suggestPanelColors(&pal);
    assert_eq!(colors.panelCritTextColor, "#FF3D5C");

    let emptySkin = tmp.path().join("empty");
    fs::create_dir_all(&emptySkin).unwrap();
    let emptyPal = extractSkinPalette(&emptySkin, None);
    assert!(!emptyPal.hasValidPalette);
    let fallback = suggestPanelColors(&emptyPal);
    assert_eq!(fallback.panelColor, "#2D4230");
    assert_eq!(fallback.panelAccentColor, "#2FE081");
    assert_eq!(fallback.panelTextColor, "#18B93B");
    assert_eq!(fallback.panelCritTextColor, "#FF3D5C");
}

#[test]
fn silhouetteAnalysisAndHollowOutlineMaskMatchSpec() {
    let tiny = vec![255u8; 5 * 5 * 4];
    assert!(!analyzeHeadSilhouette(&tiny, 5, 5).valid);

    // 构造 24x20 顶部双耳双峰（行 0..6 分离两峰）+ 中下部饱满脸颊的合成头部。
    let (w, h) = (24u32, 20u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut set = |x: u32, y: u32| {
        let off = ((y * w + x) * 4) as usize;
        rgba[off..off + 4].copy_from_slice(&[200, 180, 160, 255]);
    };
    for y in 0..6 {
        let half = 1 + y / 2;
        for dx in 0..half {
            set(5 + dx, y);
            set(18 - dx, y);
        }
    }
    for y in 6..20 {
        for x in 4..20 {
            set(x, y);
        }
    }
    let feat = analyzeHeadSilhouette(&rgba, w, h);
    assert!(feat.valid);
    assert!(feat.hasDistinctHorn);
    for k in 1..8 {
        assert!(feat.earProfile[k] <= feat.earProfile[k - 1] + 0.081);
        assert!((0.12..=1.05).contains(&feat.earProfile[k]));
    }

    // 单点实心掩码在 radiusSq = 5 下应生成 20 个空心外环像素，中心点保持透明。
    let mut solid = vec![false; 11 * 11];
    solid[5 * 11 + 5] = true;
    let out = buildOutlineFromSolidMask(&solid, 11, 11);
    assert_eq!(out[(5 * 11 + 5) * 4 + 3], 0);
    let mut lit = 0usize;
    for y in 0..11i32 {
        for x in 0..11i32 {
            let d2 = (x - 5) * (x - 5) + (y - 5) * (y - 5);
            let a = out[(y as usize * 11 + x as usize) * 4 + 3];
            if d2 > 0 && d2 <= 5 {
                assert_eq!(a, 255);
                lit += 1;
            } else {
                assert_eq!(a, 0);
            }
        }
    }
    assert_eq!(lit, 20);
}

#[test]
fn autoHeadGeneratesSymmetric66x69AndHollowOutline() {
    let tmp = seedExpRoot("auto_head");
    let expDir = tmp.path().join("exp");
    let pair = buildAutoHeadPair(&expDir, None).unwrap().expect("exp head should generate");
    assert_eq!((pair.width, pair.height), (66, 69));

    let (w, h) = (pair.width as usize, pair.height as usize);
    let mut middleCount = 0usize;
    let mut outlineCount = 0usize;
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let mirOff = (y * w + (w - 1 - x)) * 4;
            let ma = pair.middleRgba[off + 3];
            let oa = pair.outlineRgba[off + 3];
            assert_eq!(ma, pair.middleRgba[mirOff + 3], "middle asymmetry at ({},{})", x, y);
            assert_eq!(oa, pair.outlineRgba[mirOff + 3], "outline asymmetry at ({},{})", x, y);
            assert!(!(ma > 0 && oa > 0), "outline must be hollow at ({},{})", x, y);
            if ma > 0 {
                assert_eq!(&pair.middleRgba[off..off + 4], &[255, 255, 255, 255]);
                middleCount += 1;
            }
            if oa > 0 {
                assert_eq!(&pair.outlineRgba[off..off + 4], &[255, 255, 255, 255]);
                outlineCount += 1;
            }
        }
    }
    assert!(middleCount > 400);
    assert!(outlineCount > 150);
}

#[test]
fn autoWingedThoraxSkipsWithoutWingsAndGenerates134x101WithWings() {
    let tmp = seedExpRoot("auto_thorax");
    let expDir = tmp.path().join("exp");
    assert!(buildAutoWingedThoraxPair(&expDir).unwrap().is_none());

    writeSolidPng(&expDir.join("Wings").join("wingUL.png"), 28, 22, [235, 235, 240, 255]);
    writeSolidPng(&expDir.join("Wings").join("wingDL.png"), 24, 18, [215, 215, 225, 255]);

    let pair = buildAutoWingedThoraxPair(&expDir).unwrap().expect("winged thorax should generate");
    assert_eq!((pair.width, pair.height), (134, 101));

    let (w, h) = (pair.width as usize, pair.height as usize);
    let mut minX = w;
    let mut maxX = 0usize;
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let mirOff = (y * w + (w - 1 - x)) * 4;
            assert_eq!(pair.middleRgba[off + 3], pair.middleRgba[mirOff + 3]);
            assert!(!(pair.middleRgba[off + 3] > 0 && pair.outlineRgba[off + 3] > 0));
            if pair.middleRgba[off + 3] > 0 {
                minX = minX.min(x);
                maxX = maxX.max(x);
            }
        }
    }
    // 展开双翼跨度显著超出原版 38px 胸廓宽度。
    assert!(maxX - minX + 1 > 80);
}

#[test]
fn fkAssemblerCoversAllSixPosesFlipAndHd2x() {
    let tmp = seedExpRoot("fk_poses");
    let expDir = tmp.path().join("exp");
    let poses = [
        FkPoseKind::MenuExperiment,
        FkPoseKind::MenuMilky,
        FkPoseKind::MenuDune,
        FkPoseKind::SelectExperiment,
        FkPoseKind::SelectMilky,
        FkPoseKind::SelectDune,
    ];
    for pose in poses {
        let buf = assembleCharacter(&expDir, 0, pose, "EyeOpen");
        assert_eq!((buf.width, buf.height), (148, 148));
        assert!(buf.hasPixels, "pose {:?} should render opaque pixels", pose);
        assert!(buf.maxX > buf.minX + 10 && buf.maxY > buf.minY + 10);
    }

    // 单独放一颗非对称头饰像素到右侧，验证 SelectExperiment 水平翻转将其翻到画布左半边。
    let asymDir = tmp.path().join("asym");
    let mut headPx = vec![0u8; 26 * 12 * 4];
    for y in 2..10 {
        for x in 18..25 {
            let off = ((y * 26 + x) * 4) as usize;
            headPx[off..off + 4].copy_from_slice(&[255, 80, 80, 255]);
        }
    }
    imageOps::savePng(&asymDir.join("Head").join("experimentHeadBack.png"), 26, 12, &headPx).unwrap();
    let selExp = assembleCharacter(&asymDir, 0, FkPoseKind::SelectExperiment, "EyeOpen");
    let selDune = assembleCharacter(&asymDir, 0, FkPoseKind::SelectDune, "EyeOpen");
    assert!(selExp.hasPixels && selDune.hasPixels);
    let midExp = (selExp.minX + selExp.maxX) as f32 * 0.5;
    let midDune = (selDune.minX + selDune.maxX) as f32 * 0.5;
    assert!(midExp < 74.0 && midDune > 74.0, "SelectExperiment should mirror horizontally");

    // 2× 高清头部 + baseSizes.json 触发 296×296 升采样画布。
    let hdDir = tmp.path().join("hd");
    writeSolidPng(&hdDir.join("Head").join("experimentHeadBack.png"), 52, 24, [180, 120, 90, 255]);
    let mut bsMap = HashMap::new();
    bsMap.insert("Head/experimentHeadBack".to_string(), (26, 12));
    baseSizes::write(&hdDir, &bsMap).unwrap();
    let hdBuf = assembleCharacter(&hdDir, 0, FkPoseKind::MenuExperiment, "EyeOpen");
    assert_eq!((hdBuf.width, hdBuf.height), (296, 296));
    assert!(hdBuf.hasPixels);
}

#[test]
fn menuPortraitsSelectCardAndHighLevelEntryPointsWorkEndToEnd() {
    let tmp = seedExpRoot("menu_and_e2e");
    let expDir = tmp.path().join("exp");

    let stdSet = generateMenuPortraitSet(&expDir, None, false).unwrap().unwrap();
    assert_eq!((stdSet.width, stdSet.height), (960, 540));
    assert_eq!(stdSet.portrait.len(), 960 * 540 * 4);
    assert_eq!(stdSet.outline.len(), 960 * 540 * 4);
    assert!(stdSet.outline.chunks_exact(4).any(|p| p == [255, 255, 255, 255]));

    let hiSet = generateMenuPortraitSet(&expDir, Some("Milky"), true).unwrap().unwrap();
    assert_eq!((hiSet.width, hiSet.height), (1920, 1080));
    assert_eq!(hiSet.portraitBlink2.len(), 1920 * 1080 * 4);

    let selPair = generateSelectCardPair(&expDir, Some("Experiment")).unwrap().unwrap();
    assert_eq!((selPair.width - 6) % 3, 0);
    assert_eq!((selPair.height - 6) % 3, 0);
    let innerSolid = selPair.selectRgba.chunks_exact(4).filter(|p| p[3] >= 96).count();
    let frameSolid = selPair.selectFrameRgba.chunks_exact(4).filter(|&p| p == [255, 255, 255, 255]).count();
    assert!(frameSolid > innerSolid, "select_frame must dilate solid silhouette");
    for (inp, frp) in selPair.selectRgba.chunks_exact(4).zip(selPair.selectFrameRgba.chunks_exact(4)) {
        if inp[3] >= 96 {
            assert_eq!(frp, [255, 255, 255, 255]);
        }
    }

    // 验证高层入口：生成医疗资源（含覆盖保护和 woundview.json 配色更新）、重置 20 张原版图、生成菜单图集。
    let wv1 = generateWoundViewAssets(tmp.path(), "exp", Some("Milky"), true, true).unwrap();
    assert!(wv1.writtenFiles.contains(&"WoundView/Milky/headMiddle.png".to_string()));
    assert!(wv1.writtenFiles.contains(&"WoundView/Milky/headoutline.png".to_string()));
    assert!(wv1.writtenFiles.contains(&"WoundView/woundview.json".to_string()));
    assert!(wv1.suggestedColors.is_some());

    let wv2 = generateWoundViewAssets(tmp.path(), "exp", Some("Milky"), false, false).unwrap();
    assert_eq!(wv2.skippedFiles.len(), 2);

    let reset = resetWoundViewToExp(tmp.path(), "exp", Some("Dune")).unwrap();
    assert_eq!(reset.writtenFiles.len(), 20);
    assert!(expDir.join("WoundView").join("Dune").join("headMiddle.png").is_file());

    let menuRes = generateMenuPortraits(tmp.path(), "exp", Some("common"), true, true, false, true).unwrap();
    assert_eq!(menuRes.writtenFiles.len(), 6);
    assert!(expDir.join("Menu").join("portrait.png").is_file());
    assert!(expDir.join("Menu").join("select_frame.png").is_file());
}
