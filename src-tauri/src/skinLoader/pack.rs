// zip 皮肤包导入导出与 `baseSizes.json` 自动回填。

use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::apiLayer::ApiError;
use crate::dataPaths;

use super::packClassify::{classifyEntry, isExportable, EntryKind};
use super::{isPng, readPngDimensions, SPECIES_SUBDIRS};

const MAX_ZIP_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ZIP_FILES: usize = 2048;

fn defaultTrue() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResult {
    pub imported: usize,
    pub skipped: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportLayout {
    Flat,
    Categorized,
}

impl ExportLayout {
    pub fn fromStr(s: &str) -> Self {
        match s {
            "flat" | "topLevel" => ExportLayout::Flat,
            _ => ExportLayout::Categorized,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportPackOptions {
    pub layout: ExportLayout,
    #[serde(default)]
    pub includeBlood: bool,
    #[serde(default = "defaultTrue")]
    pub includeMenu: bool,
}

impl Default for ExportPackOptions {
    fn default() -> Self {
        Self {
            layout: ExportLayout::Categorized,
            includeBlood: false,
            includeMenu: true,
        }
    }
}

/// 打包皮肤目录为 zip（默认包含 `Menu/`；完整参数请调用 `exportSkinPackWithOptions`）。
pub fn exportSkinPack(
    skinDir: &Path,
    zipPath: &Path,
    layout: ExportLayout,
    includeBlood: bool,
) -> Result<usize, ApiError> {
    exportSkinPackWithOptions(
        skinDir,
        zipPath,
        ExportPackOptions {
            layout,
            includeBlood,
            includeMenu: true,
        },
    )
}

/// 按选项打包皮肤目录为 zip（含 `Body/Head/Wings/Accessories/WoundView`、可选 `Menu`/`Blood` 及根级配置，排除 `layers/`）。
pub fn exportSkinPackWithOptions(
    skinDir: &Path,
    zipPath: &Path,
    options: ExportPackOptions,
) -> Result<usize, ApiError> {
    if !skinDir.is_dir() {
        return Err(ApiError {
            code: "skin_not_found".into(),
            message: format!("skin directory not found: {}", skinDir.display()),
        });
    }
    let skinName = skinDir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("skin");
    let prefix = format!("{}/", skinName);
    let categoryDir = |cat: &str| -> String {
        match options.layout {
            ExportLayout::Flat => "Body".to_string(),
            ExportLayout::Categorized => cat.to_string(),
        }
    };

    let mut rawZip = Vec::new();
    let mut count = 0usize;
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut rawZip));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        for cat in ["Body", "Head", "Wings", "Accessories"] {
            let dstCat = categoryDir(cat);
            count += writeFlatCategoryDir(&mut zip, opts, &prefix, &skinDir.join(cat), &dstCat)?;
        }

        // WoundView 与 Menu 含一级物种覆盖目录，Flat 布局也保留各自目录避免同名碰撞。
        count += writeSpeciesAwareDir(
            &mut zip,
            opts,
            &prefix,
            &skinDir.join("WoundView"),
            "WoundView",
            "woundview.json",
        )?;

        if options.includeMenu {
            count += writeSpeciesAwareDir(
                &mut zip,
                opts,
                &prefix,
                &skinDir.join("Menu"),
                "Menu",
                "menu.json",
            )?;
        }

        for meta in [
            "wings.json",
            "accessories.json",
            "baseSizes.json",
            "Default.txt",
            "dialogue.json",
            "woundview.json",
        ] {
            let metaPath = skinDir.join(meta);
            if metaPath.is_file() {
                let bytes = fs::read(&metaPath).map_err(|e| ioErr("read", &metaPath, e))?;
                writeZipEntry(&mut zip, opts, &prefix, meta, &bytes)?;
                count += 1;
            }
        }

        if options.includeBlood {
            let bloodPath = skinDir.join("blood.json");
            if bloodPath.is_file() {
                let bytes = fs::read(&bloodPath).map_err(|e| ioErr("read", &bloodPath, e))?;
                writeZipEntry(&mut zip, opts, &prefix, "blood.json", &bytes)?;
                count += 1;
            }
            let dstCat = categoryDir("Blood");
            count += writeFlatCategoryDir(&mut zip, opts, &prefix, &skinDir.join("Blood"), &dstCat)?;
        }
        zip.finish().map_err(zipErr)?;
    }

    dataPaths::atomicWrite(zipPath, &rawZip).map_err(|e| ioErr("write zip", zipPath, e))?;
    Ok(count)
}

fn writeZipEntry(
    zip: &mut zip::ZipWriter<Cursor<&mut Vec<u8>>>,
    opts: zip::write::SimpleFileOptions,
    prefix: &str,
    relInZip: &str,
    bytes: &[u8],
) -> Result<(), ApiError> {
    let entryPath = format!("{}{}", prefix, relInZip);
    zip.start_file(&entryPath, opts).map_err(zipErr)?;
    zip.write_all(bytes).map_err(|e| ApiError {
        code: "zip_failed".into(),
        message: format!("write zip entry {} failed: {}", entryPath, e),
    })?;
    Ok(())
}

fn writeFlatCategoryDir(
    zip: &mut zip::ZipWriter<Cursor<&mut Vec<u8>>>,
    opts: zip::write::SimpleFileOptions,
    prefix: &str,
    srcDir: &Path,
    relDirInZip: &str,
) -> Result<usize, ApiError> {
    let Ok(entries) = fs::read_dir(srcDir) else {
        return Ok(0);
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && isExportable(p))
        .collect();
    files.sort();
    let mut written = 0usize;
    for path in files {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let rel = format!("{}/{}", relDirInZip, fname);
        let bytes = fs::read(&path).map_err(|e| ioErr("read", &path, e))?;
        writeZipEntry(zip, opts, prefix, &rel, &bytes)?;
        written += 1;
    }
    Ok(written)
}

fn writeSpeciesAwareDir(
    zip: &mut zip::ZipWriter<Cursor<&mut Vec<u8>>>,
    opts: zip::write::SimpleFileOptions,
    prefix: &str,
    srcDir: &Path,
    catName: &str,
    configFile: &str,
) -> Result<usize, ApiError> {
    if !srcDir.is_dir() {
        return Ok(0);
    }
    let mut written = writeFlatCategoryDir(zip, opts, prefix, srcDir, catName)?;
    let cfgPath = srcDir.join(configFile);
    if cfgPath.is_file() {
        let bytes = fs::read(&cfgPath).map_err(|e| ioErr("read", &cfgPath, e))?;
        let rel = format!("{}/{}", catName, configFile);
        writeZipEntry(zip, opts, prefix, &rel, &bytes)?;
        written += 1;
    }
    for &species in SPECIES_SUBDIRS {
        let subDir = srcDir.join(species);
        if subDir.is_dir() {
            let relDir = format!("{}/{}", catName, species);
            written += writeFlatCategoryDir(zip, opts, prefix, &subDir, &relDir)?;
        }
    }
    Ok(written)
}

/// 解压皮肤包 zip 到目标皮肤目录，拦截路径穿越与超大压缩炸弹，缺失 `baseSizes.json` 时自动补建。
pub fn importSkinPack(
    zipPath: &Path,
    skinRoot: &Path,
    overwrite: bool,
) -> Result<ImportResult, ApiError> {
    let file = fs::File::open(zipPath).map_err(|e| ioErr("open zip", zipPath, e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| ApiError {
        code: "not_a_zip".into(),
        message: format!("not a zip: {}", e),
    })?;
    if archive.len() > MAX_ZIP_FILES {
        return Err(ApiError {
            code: "zip_too_large".into(),
            message: format!("zip contains too many entries: {}", archive.len()),
        });
    }
    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut totalBytes = 0u64;
    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).map_err(zipErr)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        match classifyEntry(&name) {
            EntryKind::Unsafe => {
                return Err(ApiError {
                    code: "unsafe_path".into(),
                    message: format!("unsafe zip entry: {}", name),
                });
            }
            EntryKind::Drop => continue,
            EntryKind::Accept(rel) => {
                let target = skinRoot.join(&rel);
                if !overwrite && target.exists() {
                    skipped += 1;
                    continue;
                }
                let mut buf = Vec::new();
                entry
                    .take(MAX_ZIP_ENTRY_BYTES + 1)
                    .read_to_end(&mut buf)
                    .map_err(|e| ioErr("read zip entry", zipPath, e))?;
                if (buf.len() as u64) > MAX_ZIP_ENTRY_BYTES {
                    return Err(ApiError {
                        code: "zip_too_large".into(),
                        message: format!("zip entry {} exceeds {} bytes", name, MAX_ZIP_ENTRY_BYTES),
                    });
                }
                totalBytes = totalBytes.saturating_add(buf.len() as u64);
                if totalBytes > MAX_ZIP_TOTAL_BYTES {
                    return Err(ApiError {
                        code: "zip_too_large".into(),
                        message: format!("zip total size exceeds {} bytes", MAX_ZIP_TOTAL_BYTES),
                    });
                }
                dataPaths::atomicWrite(&target, &buf).map_err(|e| ioErr("write", &target, e))?;
                imported += 1;
            }
        }
    }
    let _ = writeBaseSizesForSkin(skinRoot);
    Ok(ImportResult { imported, skipped })
}

/// 扫描皮肤目录补建缺失的 `<skin>/baseSizes.json`，并校验已有文件是否与实图严重失配。
/// - 缺少文件时按实图尺寸生成标准 `{ "entries": ... }`；
/// - 若已有文件（无论旧版扁平还是标准外壳）超半数实图满足 `bw > w`
///   （典型为误拷贝其它皮肤的过期 `baseSizes.json`；兼容 Milky `milkytorso` 16px 略宽于 `exp` 导致个别项 `w > bw` 的情况），
///   则按实图重建，避免预览与游戏内异常放大错位；
/// - 旧版扁平文件（SkinSync 原版会忽略）升级时同步将 `bw > w` 的异常项钳回实图尺寸，不触碰合法 `w >= bw` 的高清项。
pub fn writeBaseSizesForSkin(skinRoot: &Path) -> Result<(), ApiError> {
    let target = skinRoot.join(crate::baseSizes::BASE_SIZES_FILE);
    let (allDims, recognizedDims) = scanSkinPartDimensions(skinRoot);
    if !target.exists() {
        return crate::baseSizes::write(skinRoot, &recognizedDims);
    }

    let isLegacy = crate::baseSizes::isLegacyFlat(skinRoot);
    let existing = crate::baseSizes::load(skinRoot);
    if existing.isEmpty() {
        return Ok(());
    }

    let actualLower: std::collections::HashMap<String, (u32, u32)> = allDims
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), *v))
        .collect();
    let mut matched = 0usize;
    let mut oversizedCount = 0usize;
    for (key, &(bw, _bh)) in existing.entries() {
        let actual = allDims
            .get(key)
            .or_else(|| actualLower.get(&key.to_ascii_lowercase()));
        if let Some(&(aw, _ah)) = actual {
            matched += 1;
            if bw > aw {
                oversizedCount += 1;
            }
        }
    }

    // 超半数实图基准宽大于实图宽，说明 baseSizes.json 来自其它皮肤，按实图重建。
    if matched >= 2 && oversizedCount * 2 > matched {
        if recognizedDims.is_empty() {
            let _ = fs::remove_file(&target);
            return Ok(());
        }
        return crate::baseSizes::write(skinRoot, &recognizedDims);
    }

    if isLegacy {
        if matched > 0 && oversizedCount > 0 {
            let mut sanitized = existing.entries().clone();
            for (key, val) in sanitized.iter_mut() {
                let actual = allDims
                    .get(key)
                    .or_else(|| actualLower.get(&key.to_ascii_lowercase()));
                if let Some(&(aw, ah)) = actual {
                    if val.0 > aw {
                        *val = (aw, ah);
                    }
                }
            }
            return crate::baseSizes::write(skinRoot, &sanitized);
        }
        let _ = crate::baseSizes::upgradeLegacyIfNeeded(skinRoot)?;
    }
    Ok(())
}

fn scanSkinPartDimensions(
    skinRoot: &Path,
) -> (
    std::collections::HashMap<String, (u32, u32)>,
    std::collections::HashMap<String, (u32, u32)>,
) {
    let mut allDims = std::collections::HashMap::new();
    let mut recognizedDims = std::collections::HashMap::new();
    for cat in ["Body", "Head", "Wings", "Accessories"] {
        let dir = skinRoot.join(cat);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !isPng(&path) {
                continue;
            }
            let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if fname.to_ascii_lowercase().ends_with(".zones.png") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((w, h)) = readPngDimensions(&path) else {
                continue;
            };
            let key = crate::baseSizes::keyFor(cat, stem);
            allDims.insert(key.clone(), (w, h));
            if crate::baseSizes::isRecognizedPart(cat, stem) {
                recognizedDims.insert(key, (w, h));
            }
        }
    }
    (allDims, recognizedDims)
}

fn zipErr(e: zip::result::ZipError) -> ApiError {
    ApiError { code: "zip_failed".into(), message: format!("zip op failed: {}", e) }
}

fn ioErr(action: &str, path: &Path, e: io::Error) -> ApiError {
    ApiError { code: "io_failed".into(), message: format!("{} {} failed: {}", action, path.display(), e) }
}

#[cfg(test)]
mod skinPackTests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "spe_skinPack_{}_{}_{}_{}",
                tag, std::process::id(), nanos, SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("mkdir tmp");
            TempDir(path)
        }
        fn path(&self) -> &Path { &self.0 }
    }
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn writePng(path: &Path) {
        writePngSized(path, 1, 1);
    }

    fn writePngSized(path: &Path, w: u32, h: u32) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).expect("mkdir png parent");
        }
        image::RgbaImage::from_pixel(w, h, image::Rgba([1, 2, 3, 255]))
            .save(path)
            .expect("write png");
    }

    fn encodePngBytes(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("encode png");
        out.into_inner()
    }

    fn buildZip(zipPath: &Path, entries: &[(&str, &[u8])]) {
        let mut zw = zip::ZipWriter::new(fs::File::create(zipPath).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }

    fn listZipEntries(zipPath: &Path) -> Vec<String> {
        let mut a = zip::ZipArchive::new(fs::File::open(zipPath).unwrap()).unwrap();
        let mut names: Vec<String> = (0..a.len()).map(|i| a.by_index(i).unwrap().name().to_string()).collect();
        names.sort();
        names
    }

    #[test]
    fn exportEmptyRootProducesZeroEntries() {
        let tmp = TempDir::new("expEmpty");
        let skinDir = tmp.path().join("st1");
        fs::create_dir_all(&skinDir).unwrap();
        let zipPath = tmp.path().join("out.zip");
        let n = exportSkinPack(&skinDir, &zipPath, ExportLayout::Categorized, false).expect("export");
        assert_eq!(n, 0);
        assert!(listZipEntries(&zipPath).is_empty());
    }

    #[test]
    fn exportFlatLayoutPutsBodyHeadWingsUnderBody() {
        let tmp = TempDir::new("expFlat");
        let skinDir = tmp.path().join("st1");
        for d in ["Body", "Head", "Wings"] {
            fs::create_dir_all(skinDir.join(d)).unwrap();
        }
        writePng(&skinDir.join("Body/UpTorso.png"));
        writePng(&skinDir.join("Head/EyeOpen.png"));
        writePng(&skinDir.join("Wings/wingUL.png"));

        let zipPath = tmp.path().join("out.zip");
        let n = exportSkinPack(&skinDir, &zipPath, ExportLayout::Flat, false).expect("export");
        assert_eq!(n, 3);
        assert_eq!(
            listZipEntries(&zipPath),
            vec!["st1/Body/EyeOpen.png", "st1/Body/UpTorso.png", "st1/Body/wingUL.png"]
        );
    }

    #[test]
    fn exportAndImportRoundTripWoundViewMenuAndDialogue() {
        let tmp = TempDir::new("expExt");
        let skinDir = tmp.path().join("oc1");
        for d in [
            "Body",
            "WoundView",
            "WoundView/Experiment",
            "Menu",
            "Menu/Milky",
        ] {
            fs::create_dir_all(skinDir.join(d)).unwrap();
        }
        writePng(&skinDir.join("Body/UpTorso.png"));
        writePng(&skinDir.join("WoundView/thoraxMiddle.png"));
        writePng(&skinDir.join("WoundView/Experiment/headoutline.png"));
        fs::write(skinDir.join("WoundView/woundview.json"), b"{\"version\":1}").unwrap();
        fs::write(skinDir.join("woundview.json"), b"{\"panelColor\":\"#2D4230\"}").unwrap();
        writePng(&skinDir.join("Menu/portrait.png"));
        writePng(&skinDir.join("Menu/Milky/select.png"));
        fs::write(skinDir.join("Menu/menu.json"), b"{\"version\":1}").unwrap();
        fs::write(skinDir.join("dialogue.json"), b"{\"version\":1,\"lines\":{}}").unwrap();

        let zipWithMenu = tmp.path().join("withMenu.zip");
        let n = exportSkinPack(&skinDir, &zipWithMenu, ExportLayout::Categorized, false)
            .expect("export with menu");
        assert_eq!(n, 9);
        assert_eq!(
            listZipEntries(&zipWithMenu),
            vec![
                "oc1/Body/UpTorso.png",
                "oc1/Menu/Milky/select.png",
                "oc1/Menu/menu.json",
                "oc1/Menu/portrait.png",
                "oc1/WoundView/Experiment/headoutline.png",
                "oc1/WoundView/thoraxMiddle.png",
                "oc1/WoundView/woundview.json",
                "oc1/dialogue.json",
                "oc1/woundview.json",
            ]
        );

        let zipNoMenu = tmp.path().join("noMenu.zip");
        let nNoMenu = exportSkinPackWithOptions(
            &skinDir,
            &zipNoMenu,
            ExportPackOptions {
                layout: ExportLayout::Categorized,
                includeBlood: false,
                includeMenu: false,
            },
        )
        .expect("export without menu");
        assert_eq!(nNoMenu, 6);
        assert!(!listZipEntries(&zipNoMenu).iter().any(|e| e.contains("/Menu/")));

        let reimp = tmp.path().join("reimp");
        let res = importSkinPack(&zipWithMenu, &reimp, true).expect("reimport");
        assert_eq!(res.imported, 9);
        assert!(reimp.join("WoundView/Experiment/headoutline.png").is_file());
        assert!(reimp.join("WoundView/woundview.json").is_file());
        assert!(reimp.join("woundview.json").is_file());
        assert!(reimp.join("Menu/Milky/select.png").is_file());
        assert!(reimp.join("Menu/menu.json").is_file());
        assert!(reimp.join("dialogue.json").is_file());
        assert!(!reimp.join("Body/portrait.png").exists());
        assert!(!reimp.join("Body/select.png").exists());
    }

    #[test]
    fn exportCategorizedKeepsZonesAndWingsAndRoundTrips() {
        let tmp = TempDir::new("expCat");
        let skinDir = tmp.path().join("st1");
        for d in ["Body", "Head", "Wings"] {
            fs::create_dir_all(skinDir.join(d)).unwrap();
        }
        writePng(&skinDir.join("Body/UpTorso.png"));
        fs::write(skinDir.join("Body/notes.txt"), b"hi").unwrap();
        writePng(&skinDir.join("Head/EyeOpen.png"));
        writePng(&skinDir.join("Head/EyeOpen.zones.png"));
        fs::write(skinDir.join("Head/EyeOpen.zones.json"), b"{\"zones\":[]}").unwrap();
        writePng(&skinDir.join("Wings/wingUL.png"));
        fs::write(skinDir.join("wings.json"), b"{\"wingUL\":{\"x\":-2}}").unwrap();
        fs::write(
            skinDir.join("baseSizes.json"),
            b"{\"entries\":{\"Body/UpTorso\":[12,18]}}",
        )
        .unwrap();

        let zipPath = tmp.path().join("out.zip");
        let n = exportSkinPack(&skinDir, &zipPath, ExportLayout::Categorized, false).expect("export");
        assert_eq!(n, 8);
        let reimp = tmp.path().join("reimp");
        let r = importSkinPack(&zipPath, &reimp, true).expect("reimport");
        assert_eq!(r.imported, 8);
        assert!(reimp.join("Head/EyeOpen.zones.json").is_file());
        assert!(reimp.join("Wings/wingUL.png").is_file());
        assert_eq!(
            fs::read_to_string(reimp.join("wings.json")).unwrap(),
            "{\"wingUL\":{\"x\":-2}}"
        );
    }

    #[test]
    fn importHandlesOverwriteJunkKeywordsAndZipSlip() {
        let tmp = TempDir::new("impAll");
        let out = tmp.path().join("out");
        fs::create_dir_all(out.join("Body")).unwrap();
        fs::write(out.join("Body/UpTorso.png"), b"OLD").unwrap();

        let zipPath = tmp.path().join("in.zip");
        buildZip(
            &zipPath,
            &[
                ("Body/UpTorso.png", b"NEW"),
                ("Body/HeadDefault.png", b"HEAD"),
                ("Body/wingUL.png", b"WING"),
                ("Body/autopump.zones.png", b"ACC"),
                ("Body/nosebleed.png", b"BLOOD"),
                ("README.md", b"drop"),
                ("__MACOSX/Body/._UpTorso.png", b"junk"),
            ],
        );
        let r = importSkinPack(&zipPath, &out, false).expect("import");
        assert_eq!(r.imported, 4);
        assert_eq!(r.skipped, 1);
        assert_eq!(fs::read(out.join("Body/UpTorso.png")).unwrap(), b"OLD");
        assert_eq!(fs::read(out.join("Head/HeadDefault.png")).unwrap(), b"HEAD");
        assert_eq!(fs::read(out.join("Wings/wingUL.png")).unwrap(), b"WING");
        assert_eq!(fs::read(out.join("Accessories/autopump.zones.png")).unwrap(), b"ACC");
        assert_eq!(fs::read(out.join("Blood/nosebleed.png")).unwrap(), b"BLOOD");
        assert!(!out.join("README.md").exists());

        let evilZip = tmp.path().join("evil.zip");
        buildZip(&evilZip, &[("../evil.png", b"x")]);
        let err = importSkinPack(&evilZip, &out, true).expect_err("must reject");
        assert_eq!(err.code, "unsafe_path");
    }

    #[test]
    fn importRebuildsStaleOversizedBaseSizesAndPreservesHdSkins() {
        let tmp = TempDir::new("staleBaseSizes");

        // 1. 复现 dune.zip：旧版扁平 baseSizes.json 中绝大多数部位基准宽大于实图宽，且无高清部件。
        let duneZip = tmp.path().join("dune.zip");
        let headPng = encodePngBytes(20, 26);
        let eyePng = encodePngBytes(20, 26);
        let tailPng = encodePngBytes(58, 32);
        let torsoPng = encodePngBytes(8, 12);
        let handPng = encodePngBytes(6, 6);
        let staleLegacy = br#"{
            "Body/experimentTail": [80, 24],
            "Body/experimentUpTorso": [14, 12],
            "Head/experimentEyeOpen": [26, 12],
            "Head/experimentHeadBack": [40, 24]
        }"#;
        buildZip(
            &duneZip,
            &[
                ("dune/baseSizes.json", staleLegacy),
                ("dune/Body/experimentTail.png", &tailPng),
                ("dune/Body/experimentUpTorso.png", &torsoPng),
                ("dune/Body/experimentHand.png", &handPng),
                ("dune/Body/experimentHandAlt.png", &handPng),
                ("dune/Head/experimentHeadBack.png", &headPng),
                ("dune/Head/experimentEyeOpen.png", &eyePng),
            ],
        );
        let duneOut = tmp.path().join("dune");
        importSkinPack(&duneZip, &duneOut, true).expect("import dune");
        let healed = crate::baseSizes::load(&duneOut);
        assert_eq!(healed.get("Head/experimentHeadBack"), Some((20, 26)));
        assert_eq!(healed.get("Head/experimentEyeOpen"), Some((20, 26)));
        assert_eq!(healed.get("Body/experimentTail"), Some((58, 32)));
        assert_eq!(healed.get("Body/experimentUpTorso"), Some((8, 12)));
        assert_eq!(healed.get("Body/experimentHand"), Some((6, 6)));
        assert_eq!(healed.get("Body/experimentHandAlt"), Some((6, 6)));
        assert!(!crate::baseSizes::isLegacyFlat(&duneOut));

        // 2. 已被旧版本升级为标准 entries 外壳的过期 baseSizes.json，再次校准也能自愈。
        let staleEntries = br#"{
            "entries": {
                "Body/experimentTail": [80, 24],
                "Body/experimentUpTorso": [14, 12],
                "Head/experimentEyeOpen": [26, 12],
                "Head/experimentHeadBack": [40, 24]
            }
        }"#;
        fs::write(duneOut.join("baseSizes.json"), staleEntries).unwrap();
        writeBaseSizesForSkin(&duneOut).expect("heal entries");
        let healedAgain = crate::baseSizes::load(&duneOut);
        assert_eq!(healedAgain.get("Head/experimentHeadBack"), Some((20, 26)));
        assert_eq!(healedAgain.get("Body/experimentTail"), Some((58, 32)));

        // 3. 模拟 Milky（上躯干 16x10 比 exp/过期表 14x12 更宽，但头眼尾等超半数部位实图更小）：仍应触发自愈。
        let milkyDir = tmp.path().join("milky");
        writePngSized(&milkyDir.join("Body/experimentUpTorso.png"), 16, 10);
        writePngSized(&milkyDir.join("Body/experimentTail.png"), 48, 20);
        writePngSized(&milkyDir.join("Head/experimentHeadBack.png"), 14, 14);
        writePngSized(&milkyDir.join("Head/experimentEyeOpen.png"), 14, 14);
        fs::write(
            milkyDir.join("baseSizes.json"),
            r#"{"entries":{"Body/experimentUpTorso":[14,12],"Body/experimentTail":[80,24],"Head/experimentHeadBack":[40,24],"Head/experimentEyeOpen":[26,12]}}"#,
        )
        .unwrap();
        writeBaseSizesForSkin(&milkyDir).expect("heal milky");
        let milkyBase = crate::baseSizes::load(&milkyDir);
        assert_eq!(milkyBase.get("Body/experimentUpTorso"), Some((16, 10)));
        assert_eq!(milkyBase.get("Head/experimentHeadBack"), Some((14, 14)));
        assert_eq!(milkyBase.get("Head/experimentEyeOpen"), Some((14, 14)));
        assert_eq!(milkyBase.get("Body/experimentTail"), Some((48, 20)));

        // 4. 合法 2x 高清皮肤（w > bw）必须原样保留 baseSizes.json，不得改写为 2x 实图尺寸。
        let hdDir = tmp.path().join("hd");
        writePngSized(&hdDir.join("Head/experimentHeadBack.png"), 52, 24);
        writePngSized(&hdDir.join("Body/experimentUpTorso.png"), 20, 24);
        fs::write(
            hdDir.join("baseSizes.json"),
            r#"{"entries":{"Body/experimentUpTorso":[10,12],"Head/experimentHeadBack":[26,12]}}"#,
        )
        .unwrap();
        writeBaseSizesForSkin(&hdDir).expect("keep hd");
        let hdBase = crate::baseSizes::load(&hdDir);
        assert_eq!(hdBase.get("Head/experimentHeadBack"), Some((26, 12)));
        assert_eq!(hdBase.get("Body/experimentUpTorso"), Some((10, 12)));
    }
}
