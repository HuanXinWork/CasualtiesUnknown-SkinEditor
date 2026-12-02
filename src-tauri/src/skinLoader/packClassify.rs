// 皮肤包 zip 条目安全校验与目录归类规则。

use std::path::{Path, PathBuf};

use crate::dataPaths;

use super::canonicalSpeciesName;

pub(super) enum EntryKind {
    Unsafe,
    Drop,
    Accept(PathBuf),
}

/// 医疗面板原版/物种贴图名清单，对齐 SkinSync `WoundViewAttacher.KnownWoundSpriteNames`，防止扁平包误归入 Body/Head。
const KNOWN_WOUND_STEMS: &[&str] = &[
    "abdomenMiddle",
    "abdomenOutline",
    "armMiddle",
    "armOutline",
    "crusMiddle",
    "crusOutline",
    "disfiguredExpWound",
    "eyeGoneExpWound",
    "footMiddle",
    "footOutline",
    "forearmMiddle",
    "forearmOutline",
    "handMiddle",
    "handOutline",
    "headMiddle",
    "headMiddleDune",
    "headOuterDune",
    "headoutline",
    "milkheadmiddle",
    "milkheadouter",
    "thighMiddle",
    "thighOutline",
    "thoraxMiddle",
    "thoraxOutline",
];

const HEAD_HINTS: &[&str] = &[
    "head",
    "face",
    "eye",
    "mouth",
    "hair",
    "ear",
    "horn",
    "disfigure",
];

pub(super) fn classifyEntry(name: &str) -> EntryKind {
    if name.is_empty() || name.starts_with('/') || name.starts_with('\\') {
        return EntryKind::Unsafe;
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return EntryKind::Unsafe;
    }
    let normalized = name.replace('\\', "/");
    let mut comps: Vec<&str> = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return EntryKind::Unsafe;
        }
        if seg == "__MACOSX" {
            return EntryKind::Drop;
        }
        comps.push(seg);
    }
    if comps.is_empty() {
        return EntryKind::Drop;
    }
    let fname = comps[comps.len() - 1];
    if fname.starts_with("._")
        || fname.eq_ignore_ascii_case(".DS_Store")
        || fname.eq_ignore_ascii_case("Thumbs.db")
    {
        return EntryKind::Drop;
    }
    if !dataPaths::isValidSingleSegment(fname) {
        return EntryKind::Unsafe;
    }

    let parentCat = findCategoryAncestor(&comps[..comps.len() - 1]);

    // 先处理 WoundView/ 与 Menu/（含一级物种覆盖目录及专属配置），避免被根目录规则或 Body 兜底吞并。
    if let Some((catIdx, cat @ ("WoundView" | "Menu"))) = parentCat {
        return classifySpeciesAwareCategory(cat, &comps[catIdx + 1..comps.len() - 1], fname);
    }

    for canonical in [
        "wings.json",
        "accessories.json",
        "blood.json",
        "baseSizes.json",
        "dialogue.json",
        "woundview.json",
    ] {
        if fname.eq_ignore_ascii_case(canonical) {
            return EntryKind::Accept(PathBuf::from(canonical));
        }
    }

    if fname.eq_ignore_ascii_case("Default.txt") && parentCat.is_none() {
        return EntryKind::Accept(PathBuf::from("Default.txt"));
    }

    if let Some((_, cat @ ("Blood" | "Accessories"))) = parentCat {
        if !isExportableName(fname) {
            return EntryKind::Drop;
        }
        return EntryKind::Accept(PathBuf::from(cat).join(fname));
    }

    if !isExportableName(fname) {
        return EntryKind::Drop;
    }

    let lower = fname.to_ascii_lowercase();
    if lower.ends_with(".png") || lower.ends_with(".zones.json") {
        let stem = partStemForClassify(fname);
        if isKnownWoundSpriteStem(stem) {
            return EntryKind::Accept(PathBuf::from("WoundView").join(fname));
        }
        if let Some(cat) = crate::baseSizes::categoryFor(stem) {
            return EntryKind::Accept(PathBuf::from(cat).join(fname));
        }
        let stemLower = stem.to_ascii_lowercase();
        if stemLower.contains("blood") || stemLower.contains("wing") {
            let cat = classifyByName(stem);
            return EntryKind::Accept(PathBuf::from(cat).join(fname));
        }
        if HEAD_HINTS.iter().any(|hint| stemLower.contains(hint)) {
            return EntryKind::Accept(PathBuf::from("Head").join(fname));
        }
    }

    if let Some((_, cat)) = parentCat {
        return EntryKind::Accept(PathBuf::from(cat).join(fname));
    }

    let cat = classifyByName(partStemForClassify(fname));
    EntryKind::Accept(PathBuf::from(cat).join(fname))
}

fn findCategoryAncestor(ancestors: &[&str]) -> Option<(usize, &'static str)> {
    const CATS: &[&str] = &[
        "Blood",
        "Accessories",
        "WoundView",
        "Menu",
        "Body",
        "Head",
        "Wings",
    ];
    for (idx, seg) in ancestors.iter().enumerate().rev() {
        for &cat in CATS {
            if seg.eq_ignore_ascii_case(cat) {
                return Some((idx, cat));
            }
        }
    }
    None
}

fn classifySpeciesAwareCategory(cat: &str, between: &[&str], fname: &str) -> EntryKind {
    let configFile = if cat == "WoundView" {
        "woundview.json"
    } else {
        "menu.json"
    };
    match between {
        [] => {
            if fname.eq_ignore_ascii_case(configFile) {
                EntryKind::Accept(PathBuf::from(cat).join(configFile))
            } else if isExportableName(fname) {
                EntryKind::Accept(PathBuf::from(cat).join(fname))
            } else {
                EntryKind::Drop
            }
        }
        [sub] => {
            if let Some(species) = canonicalSpeciesName(sub) {
                if isExportableName(fname) {
                    return EntryKind::Accept(PathBuf::from(cat).join(species).join(fname));
                }
            }
            EntryKind::Drop
        }
        _ => EntryKind::Drop,
    }
}

pub(super) fn isKnownWoundSpriteStem(stem: &str) -> bool {
    KNOWN_WOUND_STEMS
        .iter()
        .any(|known| stem.eq_ignore_ascii_case(known))
}

fn partStemForClassify(fname: &str) -> &str {
    let lower = fname.to_ascii_lowercase();
    if lower.ends_with(".zones.png") {
        &fname[..fname.len() - ".zones.png".len()]
    } else if lower.ends_with(".zones.json") {
        &fname[..fname.len() - ".zones.json".len()]
    } else {
        Path::new(fname)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(fname)
    }
}

fn classifyByName(stem: &str) -> &'static str {
    let lower = stem.to_ascii_lowercase();
    if lower.contains("blood") {
        return "Blood";
    }
    if lower.contains("wing") {
        return "Wings";
    }
    if HEAD_HINTS.iter().any(|hint| lower.contains(hint)) {
        return "Head";
    }
    "Body"
}

pub(super) fn isExportable(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .map(isExportableName)
        .unwrap_or(false)
}

pub(super) fn isExportableName(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png") || lower.ends_with(".txt") || lower.ends_with(".zones.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acceptPath(name: &str) -> Option<PathBuf> {
        match classifyEntry(name) {
            EntryKind::Accept(p) => Some(p),
            _ => None,
        }
    }

    #[test]
    fn classifiesWoundViewMenuAndDialogueCorrectly() {
        assert_eq!(
            acceptPath("mySkin/WoundView/woundview.json"),
            Some(PathBuf::from("WoundView").join("woundview.json"))
        );
        assert_eq!(
            acceptPath("mySkin/woundview.json"),
            Some(PathBuf::from("woundview.json"))
        );
        assert_eq!(
            acceptPath("mySkin/WoundView/Experiment/headoutline.png"),
            Some(PathBuf::from("WoundView").join("Experiment").join("headoutline.png"))
        );
        assert_eq!(
            acceptPath("WoundView/milky/thoraxMiddle.png"),
            Some(PathBuf::from("WoundView").join("Milky").join("thoraxMiddle.png"))
        );
        assert_eq!(
            acceptPath("mySkin/Menu/menu.json"),
            Some(PathBuf::from("Menu").join("menu.json"))
        );
        assert_eq!(
            acceptPath("mySkin/Menu/portrait.png"),
            Some(PathBuf::from("Menu").join("portrait.png"))
        );
        assert_eq!(
            acceptPath("mySkin/Menu/Dune/select_frame.png"),
            Some(PathBuf::from("Menu").join("Dune").join("select_frame.png"))
        );
        assert_eq!(
            acceptPath("mySkin/dialogue.json"),
            Some(PathBuf::from("dialogue.json"))
        );
    }

    #[test]
    fn neverMisclassifiesMenuOrUnknownSubdirsIntoBody() {
        assert!(matches!(
            classifyEntry("mySkin/Menu/UnknownSpecies/portrait.png"),
            EntryKind::Drop
        ));
        assert!(matches!(
            classifyEntry("mySkin/WoundView/UnknownSpecies/headoutline.png"),
            EntryKind::Drop
        ));
        assert!(matches!(
            classifyEntry("mySkin/Menu/Experiment/deep/portrait.png"),
            EntryKind::Drop
        ));
        assert!(matches!(
            classifyEntry("mySkin/Menu/README.md"),
            EntryKind::Drop
        ));
        assert_eq!(
            acceptPath("flatSkin/headoutline.png"),
            Some(PathBuf::from("WoundView").join("headoutline.png"))
        );
        assert_eq!(
            acceptPath("Body/thoraxMiddle.png"),
            Some(PathBuf::from("WoundView").join("thoraxMiddle.png"))
        );
    }

    #[test]
    fn classifiesMilkyDisfigureVariantsIntoHead() {
        assert_eq!(
            acceptPath("flatSkin/Body/experimentdisfigure1.png"),
            Some(PathBuf::from("Head").join("experimentdisfigure1.png"))
        );
        assert_eq!(
            acceptPath("flatSkin/milkyDisfigure2Healed.png"),
            Some(PathBuf::from("Head").join("milkyDisfigure2Healed.png"))
        );
    }

    #[test]
    fn rejectsUnsafePaths() {
        assert!(matches!(classifyEntry("../evil.png"), EntryKind::Unsafe));
        assert!(matches!(classifyEntry("/etc/passwd"), EntryKind::Unsafe));
        assert!(matches!(classifyEntry("C:\\evil.png"), EntryKind::Unsafe));
        assert!(matches!(
            classifyEntry("WoundView/Experiment/../../evil.png"),
            EntryKind::Unsafe
        ));
    }
}
