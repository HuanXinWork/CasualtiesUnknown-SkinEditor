// 台词原版基线判重与全作用域有效自定义统计，避免将原版游戏译文误判为已改。
#![allow(non_snake_case)]

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{
    findCharSectionRead, parseStringList, DialogueMergeMode, VanillaDialogueCatalog,
    VanillaDialogueEntry,
};
use crate::skinLoader::canonicalSpeciesName;

pub(super) fn isZhLocale(locale: Option<&str>) -> bool {
    let Some(loc) = locale.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let lower = loc.to_ascii_lowercase();
    lower == "zh" || lower.starts_with("zh-") || lower.starts_with("zh_")
}

pub(super) fn isEnOrDefaultLocale(locale: Option<&str>) -> bool {
    let Some(loc) = locale.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = loc.to_ascii_lowercase();
    lower == "en" || lower.starts_with("en-") || lower.starts_with("en_")
}

pub(super) fn linesMatchVanilla(lines: &[String], vanilla: &[String]) -> bool {
    if vanilla.is_empty() {
        return false;
    }
    let normCustom: Vec<&str> = lines.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let normVanilla: Vec<&str> = vanilla.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    !normCustom.is_empty() && normCustom == normVanilla
}

/// 判定某作用域条目是否为真正的自定义改动：replace 模式下若与对应语种原版逐句相同，则视为未改。
pub(super) fn isEffectiveCustomLines(
    lines: &[String],
    mode: DialogueMergeMode,
    locale: Option<&str>,
    vanillaEn: &[String],
    vanillaZhCn: &[String],
) -> bool {
    if !lines.iter().any(|s| !s.trim().is_empty()) {
        return false;
    }
    if mode == DialogueMergeMode::Append {
        return true;
    }
    if isZhLocale(locale) {
        return !linesMatchVanilla(lines, vanillaZhCn);
    }
    if isEnOrDefaultLocale(locale) {
        return !linesMatchVanilla(lines, vanillaEn);
    }
    true
}

pub(super) fn resolveEffectiveMode(
    root: &Map<String, Value>,
    species: Option<&str>,
    fallback: DialogueMergeMode,
) -> DialogueMergeMode {
    if let Some(sp) = species {
        if let Some(sec) = root
            .get("byCharacter")
            .and_then(|v| v.as_object())
            .and_then(|m| findCharSectionRead(m, sp))
        {
            if let Some(modeStr) = sec.get("mode").and_then(|v| v.as_str()) {
                if let Some(m) = DialogueMergeMode::fromStrOpt(modeStr) {
                    return m;
                }
            }
        }
    }
    fallback
}

pub(super) fn countAllConfiguredKeys(
    root: &Map<String, Value>,
    catalog: &VanillaDialogueCatalog,
    rootMode: DialogueMergeMode,
) -> (usize, usize) {
    let lineVanilla: BTreeMap<String, &VanillaDialogueEntry> = catalog
        .lines
        .iter()
        .map(|e| (e.key.to_ascii_lowercase(), e))
        .collect();
    let pauseVanilla: BTreeMap<String, &VanillaDialogueEntry> = catalog
        .pauseQuotes
        .iter()
        .map(|e| (e.key.to_ascii_lowercase(), e))
        .collect();

    let mut lineKeys = BTreeSet::new();
    collectSectionKeys(root, &lineVanilla, rootMode, &mut lineKeys);
    if let Some(byChar) = root.get("byCharacter").and_then(|v| v.as_object()) {
        for (spKey, secVal) in byChar {
            if let Some(secObj) = secVal.as_object() {
                let secMode = secObj
                    .get("mode")
                    .and_then(|v| v.as_str())
                    .and_then(DialogueMergeMode::fromStrOpt)
                    .unwrap_or_else(|| {
                        canonicalSpeciesName(spKey)
                            .map(|sp| resolveEffectiveMode(root, Some(sp), rootMode))
                            .unwrap_or(rootMode)
                    });
                collectSectionKeys(secObj, &lineVanilla, secMode, &mut lineKeys);
            }
        }
    }
    let mut pauseKeys = BTreeSet::new();
    collectMapKeys(root.get("pauseQuotes"), None, &pauseVanilla, rootMode, &mut pauseKeys);
    if let Some(pql) = root.get("pauseQuotesLocales").and_then(|v| v.as_object()) {
        for (locKey, locVal) in pql {
            collectMapKeys(Some(locVal), Some(locKey.as_str()), &pauseVanilla, rootMode, &mut pauseKeys);
        }
    }
    (lineKeys.len(), pauseKeys.len())
}

fn collectSectionKeys(
    sec: &Map<String, Value>,
    vanilla: &BTreeMap<String, &VanillaDialogueEntry>,
    mode: DialogueMergeMode,
    out: &mut BTreeSet<String>,
) {
    collectMapKeys(sec.get("lines"), None, vanilla, mode, out);
    if let Some(locs) = sec.get("locales").and_then(|v| v.as_object()) {
        for (locKey, locVal) in locs {
            collectMapKeys(Some(locVal), Some(locKey.as_str()), vanilla, mode, out);
        }
    }
}

fn collectMapKeys(
    val: Option<&Value>,
    locale: Option<&str>,
    vanilla: &BTreeMap<String, &VanillaDialogueEntry>,
    mode: DialogueMergeMode,
    out: &mut BTreeSet<String>,
) {
    let Some(obj) = val.and_then(|v| v.as_object()) else {
        return;
    };
    for (k, v) in obj {
        let list = parseStringList(v);
        if list.is_empty() {
            continue;
        }
        let lower = k.to_ascii_lowercase();
        let isCustom = match vanilla.get(&lower) {
            Some(refEntry) => isEffectiveCustomLines(&list, mode, locale, &refEntry.en, &refEntry.zhCn),
            None => true,
        };
        if isCustom {
            out.insert(lower);
        }
    }
}
