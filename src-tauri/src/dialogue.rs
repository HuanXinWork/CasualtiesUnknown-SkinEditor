// 角色台词与暂停语录配置（`<skin>/dialogue.json`）无损局部更新与原版双语对照库，对齐 SkinSync `DialogueConfigLoader`。
#![allow(non_snake_case)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::apiLayer::ApiError;
use crate::dataPaths;
use crate::skinLoader::canonicalSpeciesName;
use crate::woundView::isValidHexColor;

pub const DIALOGUE_CONFIG_FILE: &str = "dialogue.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DialogueMergeMode {
    #[default]
    Replace,
    Append,
}

impl DialogueMergeMode {
    pub fn asStr(self) -> &'static str {
        match self {
            DialogueMergeMode::Replace => "replace",
            DialogueMergeMode::Append => "append",
        }
    }

    pub fn fromStrOpt(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("append") {
            Some(DialogueMergeMode::Append)
        } else if s.eq_ignore_ascii_case("replace") {
            Some(DialogueMergeMode::Replace)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DialogueEntryScope {
    RootLines,
    RootLocale,
    ByCharLines,
    ByCharLocale,
    PauseQuotes,
    PauseQuotesLocale,
}

impl DialogueEntryScope {
    pub fn isPauseQuote(self) -> bool {
        matches!(self, Self::PauseQuotes | Self::PauseQuotesLocale)
    }
    pub fn requiresSpecies(self) -> bool {
        matches!(self, Self::ByCharLines | Self::ByCharLocale)
    }
    pub fn requiresLocale(self) -> bool {
        matches!(self, Self::RootLocale | Self::ByCharLocale | Self::PauseQuotesLocale)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DialogueHeaderSettings {
    pub version: u32,
    pub mode: DialogueMergeMode,
    pub textColor: String,
    pub fullMouthChars: String,
    pub underwaterChars: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DialogueScopeQuery {
    pub scope: DialogueEntryScope,
    #[serde(default)]
    pub species: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct VanillaDialogueEntry {
    pub key: String,
    pub isPauseQuote: bool,
    pub en: Vec<String>,
    pub zhCn: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct VanillaDialogueCatalog {
    pub lines: Vec<VanillaDialogueEntry>,
    pub pauseQuotes: Vec<VanillaDialogueEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DialogueEntrySummary {
    pub key: String,
    pub isPauseQuote: bool,
    pub isCustom: bool,
    pub vanillaEn: Vec<String>,
    pub vanillaZhCn: Vec<String>,
    pub customLines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DialogueSummary {
    pub exists: bool,
    pub header: DialogueHeaderSettings,
    pub scope: DialogueEntryScope,
    pub species: Option<String>,
    pub locale: Option<String>,
    pub totalEntries: usize,
    pub customEntries: usize,
    pub totalCustomLineKeys: usize,
    pub totalCustomPauseKeys: usize,
    pub entries: Vec<DialogueEntrySummary>,
}

pub fn dialogueConfigPath(skinDir: &Path) -> PathBuf {
    skinDir.join(DIALOGUE_CONFIG_FILE)
}

/// 过滤游戏内商人 NPC 专用键（对齐 SkinSync `DialogueConfigLoader.IsTraderOnlyKey`）。
pub fn isTraderOnlyKey(key: &str) -> bool {
    if key.is_empty() {
        return true;
    }
    let lower = key.to_ascii_lowercase();
    if lower.starts_with("trader") {
        return true;
    }
    lower.ends_with("response") && lower != "swingresponse" && lower != "labresponse"
}

/// 从编译期内嵌 `exp/dialogue.json` 加载 88 条玩家台词 + 8 类暂停语录原版中英对照；缺失时回退 `<skinRoot>/exp/dialogue.json`。
pub fn loadVanillaDialogueCatalog(skinRoot: Option<&Path>) -> VanillaDialogueCatalog {
    let bytes = crate::embeddedTemplateBytes(DIALOGUE_CONFIG_FILE).or_else(|| {
        let p = skinRoot?.join("exp").join(DIALOGUE_CONFIG_FILE);
        fs::read(p).ok()
    });
    bytes.as_deref().map(parseVanillaCatalogBytes).unwrap_or_default()
}

pub fn parseVanillaCatalogBytes(bytes: &[u8]) -> VanillaDialogueCatalog {
    let Ok(raw) = std::str::from_utf8(bytes) else {
        return VanillaDialogueCatalog::default();
    };
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(text) else {
        return VanillaDialogueCatalog::default();
    };
    let enLines = extractLineMap(root.get("lines"));
    let zhLines = extractNestedLocaleMap(&root, "locales", "zh-CN");
    let enPause = extractLineMap(root.get("pauseQuotes"));
    let zhPause = extractNestedLocaleMap(&root, "pauseQuotesLocales", "zh-CN");
    VanillaDialogueCatalog {
        lines: buildVanillaEntries(&enLines, &zhLines, false, true),
        pauseQuotes: buildVanillaEntries(&enPause, &zhPause, true, false),
    }
}

/// 查询指定作用域的台词汇总（含原版 EN / zh-CN 对照、当前作用域自定义句与已自定义统计）。
pub fn queryDialogueSummary(
    skinDir: &Path,
    skinRoot: Option<&Path>,
    query: &DialogueScopeQuery,
) -> Result<DialogueSummary, ApiError> {
    let (normSpecies, normLocale) = validateScopeQuery(query)?;
    let catalog = loadVanillaDialogueCatalog(skinRoot);
    let path = dialogueConfigPath(skinDir);
    let (exists, rootOpt) = if path.is_file() {
        (true, Some(readRootObject(&path)?))
    } else {
        (false, None)
    };
    let header = rootOpt.as_ref().map(readHeaderFromRoot).unwrap_or_else(|| {
        DialogueHeaderSettings { version: 1, ..Default::default() }
    });
    let customMap = rootOpt
        .as_ref()
        .and_then(|r| resolveTargetLineMapRead(r, query.scope, normSpecies.as_deref(), normLocale.as_deref()))
        .map(extractLineMapFromObj)
        .unwrap_or_default();

    let isPause = query.scope.isPauseQuote();
    let vanillaSource = if isPause { &catalog.pauseQuotes } else { &catalog.lines };
    let mut vanillaByKey: BTreeMap<String, &VanillaDialogueEntry> = BTreeMap::new();
    let mut allKeys = BTreeSet::new();
    for entry in vanillaSource {
        vanillaByKey.insert(entry.key.to_ascii_lowercase(), entry);
        allKeys.insert(entry.key.clone());
    }
    for customKey in customMap.keys() {
        if !isPause && isTraderOnlyKey(customKey) {
            continue;
        }
        if !vanillaByKey.contains_key(&customKey.to_ascii_lowercase()) {
            allKeys.insert(customKey.clone());
        }
    }

    let mut entries = Vec::with_capacity(allKeys.len());
    let mut customEntries = 0usize;
    let effectiveMode = rootOpt
        .as_ref()
        .map(|r| resolveEffectiveMode(r, normSpecies.as_deref(), header.mode))
        .unwrap_or(header.mode);
    for key in allKeys {
        let (vanillaEn, vanillaZhCn) = vanillaByKey
            .get(&key.to_ascii_lowercase())
            .map(|v| (v.en.clone(), v.zhCn.clone()))
            .unwrap_or_default();
        let rawCustomLines = lookupLinesCaseInsensitive(&customMap, &key);
        let isCustom = isEffectiveCustomLines(
            &rawCustomLines,
            effectiveMode,
            normLocale.as_deref(),
            &vanillaEn,
            &vanillaZhCn,
        );
        if isCustom {
            customEntries += 1;
        }
        // 与原版逐句一致的基线翻译不视为已自定义，返回空列表避免把原版译文误当成草稿。
        let customLines = if isCustom { rawCustomLines } else { Vec::new() };
        entries.push(DialogueEntrySummary {
            key,
            isPauseQuote: isPause,
            isCustom,
            vanillaEn,
            vanillaZhCn,
            customLines,
        });
    }
    let (totalCustomLineKeys, totalCustomPauseKeys) = rootOpt
        .as_ref()
        .map(|r| countAllConfiguredKeys(r, &catalog, header.mode))
        .unwrap_or((0, 0));

    Ok(DialogueSummary {
        exists,
        header,
        scope: query.scope,
        species: normSpecies,
        locale: normLocale,
        totalEntries: entries.len(),
        customEntries,
        totalCustomLineKeys,
        totalCustomPauseKeys,
        entries,
    })
}

/// 无损更新 `dialogue.json` 顶层设置（`mode` / `textColor` / `fullMouthChars` / `underwaterChars`）。
pub fn saveDialogueHeader(
    skinDir: &Path,
    mode: DialogueMergeMode,
    textColor: &str,
    fullMouthChars: &str,
    underwaterChars: &str,
) -> Result<(), ApiError> {
    ensureSkinDirExists(skinDir)?;
    if !isValidHexColor(textColor) {
        return Err(apiErr("invalid_color", format!("invalid dialogue textColor: '{}'", textColor)));
    }
    let path = dialogueConfigPath(skinDir);
    let mut root = loadOrCreateRootObject(&path)?;
    if !root.contains_key("version") {
        root.insert("version".into(), Value::from(1));
    }
    root.insert("mode".into(), Value::String(mode.asStr().to_string()));
    root.insert("textColor".into(), Value::String(textColor.trim().to_string()));
    root.insert("fullMouthChars".into(), Value::String(fullMouthChars.to_string()));
    root.insert("underwaterChars".into(), Value::String(underwaterChars.to_string()));
    writeRootObject(&path, &root)
}

/// 无损更新单条台词或暂停语录；清理空白后若为空（或 replace 模式下与原版逐句一致）则删除该 key 实现稀疏落盘。
pub fn saveDialogueEntry(
    skinDir: &Path,
    query: &DialogueScopeQuery,
    key: &str,
    lines: &[String],
) -> Result<(), ApiError> {
    saveDialogueEntryWithCatalog(skinDir, None, query, key, lines).map(|_| ())
}

/// 同 `saveDialogueEntry`，额外返回是否已移除该覆写键（恢复原版）。
pub fn saveDialogueEntryWithCatalog(
    skinDir: &Path,
    skinRoot: Option<&Path>,
    query: &DialogueScopeQuery,
    key: &str,
    lines: &[String],
) -> Result<bool, ApiError> {
    ensureSkinDirExists(skinDir)?;
    let trimmedKey = key.trim();
    if trimmedKey.is_empty() {
        return Err(apiErr("invalid_key", "dialogue key must not be empty"));
    }
    let (normSpecies, normLocale) = validateScopeQuery(query)?;
    let cleanedStrings: Vec<String> = lines
        .iter()
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .collect();

    let path = dialogueConfigPath(skinDir);
    let mut root = loadOrCreateRootObject(&path)?;
    let headerMode = readHeaderFromRoot(&root).mode;
    let effectiveMode = resolveEffectiveMode(&root, normSpecies.as_deref(), headerMode);

    let shouldRemove = if cleanedStrings.is_empty() {
        true
    } else if effectiveMode == DialogueMergeMode::Replace {
        let catalog = loadVanillaDialogueCatalog(skinRoot);
        let vanillaList = if query.scope.isPauseQuote() {
            &catalog.pauseQuotes
        } else {
            &catalog.lines
        };
        vanillaList
            .iter()
            .find(|v| v.key.eq_ignore_ascii_case(trimmedKey))
            .is_some_and(|v| {
                !isEffectiveCustomLines(
                    &cleanedStrings,
                    effectiveMode,
                    normLocale.as_deref(),
                    &v.en,
                    &v.zhCn,
                )
            })
    } else {
        false
    };

    let cleaned: Vec<Value> = if shouldRemove {
        Vec::new()
    } else {
        cleanedStrings.into_iter().map(Value::String).collect()
    };

    if let Some(targetMap) = resolveTargetLineMapMut(
        &mut root,
        query.scope,
        normSpecies.as_deref(),
        normLocale.as_deref(),
        !cleaned.is_empty(),
    ) {
        if cleaned.is_empty() {
            removeKeyCaseInsensitive(targetMap, trimmedKey);
        } else {
            let existingKey = findKeyCaseInsensitive(targetMap, trimmedKey)
                .unwrap_or_else(|| trimmedKey.to_string());
            targetMap.insert(existingKey, Value::Array(cleaned));
        }
    }
    writeRootObject(&path, &root)?;
    Ok(shouldRemove)
}

fn apiErr(code: &str, msg: impl Into<String>) -> ApiError {
    ApiError { code: code.into(), message: msg.into() }
}

fn ensureSkinDirExists(skinDir: &Path) -> Result<(), ApiError> {
    if !skinDir.is_dir() {
        return Err(apiErr("skin_not_found", format!("skin directory not found: {}", skinDir.display())));
    }
    Ok(())
}

fn validateScopeQuery(query: &DialogueScopeQuery) -> Result<(Option<String>, Option<String>), ApiError> {
    let normSpecies = if query.scope.requiresSpecies() {
        let raw = query.species.as_deref().unwrap_or("Experiment");
        let sp = canonicalSpeciesName(raw)
            .ok_or_else(|| apiErr("invalid_species", format!("invalid dialogue species: {}", raw)))?;
        Some(sp.to_string())
    } else {
        None
    };
    let normLocale = if query.scope.requiresLocale() {
        let raw = query.locale.as_deref().unwrap_or("").trim();
        if raw.is_empty() {
            return Err(apiErr("invalid_locale", "locale must not be empty for locale scope"));
        }
        Some(raw.to_string())
    } else {
        None
    };
    Ok((normSpecies, normLocale))
}

fn readRootObject(path: &Path) -> Result<Map<String, Value>, ApiError> {
    let raw = fs::read_to_string(path)
        .map_err(|e| apiErr("io_failed", format!("read {} failed: {}", path.display(), e)))?;
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let val: Value = serde_json::from_str(text)
        .map_err(|e| apiErr("parse_failed", format!("parse {} failed: {}", path.display(), e)))?;
    match val {
        Value::Object(obj) => Ok(obj),
        _ => Err(apiErr("parse_failed", format!("{} root must be a JSON object", path.display()))),
    }
}

fn loadOrCreateRootObject(path: &Path) -> Result<Map<String, Value>, ApiError> {
    if path.is_file() {
        let mut obj = readRootObject(path)?;
        obj.entry("version".to_string()).or_insert_with(|| Value::from(1));
        return Ok(obj);
    }
    let mut obj = Map::new();
    obj.insert("version".into(), Value::from(1));
    obj.insert("mode".into(), Value::String("replace".into()));
    obj.insert("textColor".into(), Value::String(String::new()));
    obj.insert("fullMouthChars".into(), Value::String(String::new()));
    obj.insert("underwaterChars".into(), Value::String(String::new()));
    obj.insert("lines".into(), Value::Object(Map::new()));
    Ok(obj)
}

fn writeRootObject(path: &Path, root: &Map<String, Value>) -> Result<(), ApiError> {
    let bytes = serde_json::to_vec_pretty(&Value::Object(root.clone()))
        .map_err(|e| apiErr("encode_failed", format!("serialize dialogue.json failed: {}", e)))?;
    dataPaths::atomicWrite(path, &bytes)
        .map_err(|e| apiErr("io_failed", format!("write {} failed: {}", path.display(), e)))
}

fn strField<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

fn readHeaderFromRoot(root: &Map<String, Value>) -> DialogueHeaderSettings {
    let version = root
        .get("version")
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)
        .unwrap_or(1);
    DialogueHeaderSettings {
        version,
        mode: DialogueMergeMode::fromStrOpt(strField(root, "mode")).unwrap_or_default(),
        textColor: strField(root, "textColor").trim().to_string(),
        fullMouthChars: strField(root, "fullMouthChars").to_string(),
        underwaterChars: strField(root, "underwaterChars").to_string(),
    }
}

fn resolveTargetLineMapRead<'a>(
    root: &'a Map<String, Value>,
    scope: DialogueEntryScope,
    species: Option<&str>,
    locale: Option<&str>,
) -> Option<&'a Map<String, Value>> {
    match scope {
        DialogueEntryScope::RootLines => root.get("lines")?.as_object(),
        DialogueEntryScope::RootLocale => {
            getObjectCaseInsensitive(root.get("locales")?.as_object()?, locale?)
        }
        DialogueEntryScope::ByCharLines => {
            findCharSectionRead(root.get("byCharacter")?.as_object()?, species?)?
                .get("lines")?
                .as_object()
        }
        DialogueEntryScope::ByCharLocale => {
            let locs = findCharSectionRead(root.get("byCharacter")?.as_object()?, species?)?
                .get("locales")?
                .as_object()?;
            getObjectCaseInsensitive(locs, locale?)
        }
        DialogueEntryScope::PauseQuotes => root.get("pauseQuotes")?.as_object(),
        DialogueEntryScope::PauseQuotesLocale => {
            getObjectCaseInsensitive(root.get("pauseQuotesLocales")?.as_object()?, locale?)
        }
    }
}

fn resolveTargetLineMapMut<'a>(
    root: &'a mut Map<String, Value>,
    scope: DialogueEntryScope,
    species: Option<&str>,
    locale: Option<&str>,
    createIfMissing: bool,
) -> Option<&'a mut Map<String, Value>> {
    match scope {
        DialogueEntryScope::RootLines => getOrCreateChildObject(root, "lines", createIfMissing),
        DialogueEntryScope::RootLocale => {
            let locs = getOrCreateChildObject(root, "locales", createIfMissing)?;
            getOrCreateChildObjectCi(locs, locale?, createIfMissing)
        }
        DialogueEntryScope::ByCharLines => {
            let byChar = getOrCreateChildObject(root, "byCharacter", createIfMissing)?;
            let sec = getOrCreateCharSectionMut(byChar, species?, createIfMissing)?;
            getOrCreateChildObject(sec, "lines", createIfMissing)
        }
        DialogueEntryScope::ByCharLocale => {
            let byChar = getOrCreateChildObject(root, "byCharacter", createIfMissing)?;
            let sec = getOrCreateCharSectionMut(byChar, species?, createIfMissing)?;
            let locs = getOrCreateChildObject(sec, "locales", createIfMissing)?;
            getOrCreateChildObjectCi(locs, locale?, createIfMissing)
        }
        DialogueEntryScope::PauseQuotes => getOrCreateChildObject(root, "pauseQuotes", createIfMissing),
        DialogueEntryScope::PauseQuotesLocale => {
            let locs = getOrCreateChildObject(root, "pauseQuotesLocales", createIfMissing)?;
            getOrCreateChildObjectCi(locs, locale?, createIfMissing)
        }
    }
}

fn getOrCreateChildObject<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
    createIfMissing: bool,
) -> Option<&'a mut Map<String, Value>> {
    if !parent.get(key).is_some_and(|v| v.is_object()) {
        if !createIfMissing {
            return None;
        }
        parent.insert(key.to_string(), Value::Object(Map::new()));
    }
    parent.get_mut(key)?.as_object_mut()
}

fn getOrCreateChildObjectCi<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
    createIfMissing: bool,
) -> Option<&'a mut Map<String, Value>> {
    let targetKey = findKeyCaseInsensitive(parent, key).unwrap_or_else(|| key.to_string());
    getOrCreateChildObject(parent, &targetKey, createIfMissing)
}

fn findCharSectionRead<'a>(
    byChar: &'a Map<String, Value>,
    canonicalSpecies: &str,
) -> Option<&'a Map<String, Value>> {
    byChar
        .iter()
        .find(|(k, _)| canonicalSpeciesName(k) == Some(canonicalSpecies))
        .and_then(|(_, v)| v.as_object())
}

fn getOrCreateCharSectionMut<'a>(
    byChar: &'a mut Map<String, Value>,
    canonicalSpecies: &str,
    createIfMissing: bool,
) -> Option<&'a mut Map<String, Value>> {
    // 优先复用既有键名（兼容 `"0"` / `"Exp"` / `"Experiment"` 等历史手写键）。
    let existingKey = byChar
        .iter()
        .find(|(k, v)| canonicalSpeciesName(k) == Some(canonicalSpecies) && v.is_object())
        .map(|(k, _)| k.clone());
    let key = match existingKey {
        Some(k) => k,
        None if createIfMissing => canonicalSpecies.to_string(),
        None => return None,
    };
    getOrCreateChildObject(byChar, &key, createIfMissing)
}

fn getObjectCaseInsensitive<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    map.get(key)
        .and_then(|v| v.as_object())
        .or_else(|| map.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| v.as_object()))
}

fn findKeyCaseInsensitive(map: &Map<String, Value>, key: &str) -> Option<String> {
    if map.contains_key(key) {
        return Some(key.to_string());
    }
    map.keys().find(|k| k.eq_ignore_ascii_case(key)).cloned()
}

fn removeKeyCaseInsensitive(map: &mut Map<String, Value>, key: &str) {
    if map.remove(key).is_none() {
        if let Some(hit) = findKeyCaseInsensitive(map, key) {
            map.remove(&hit);
        }
    }
}

fn extractNestedLocaleMap(root: &Map<String, Value>, container: &str, locale: &str) -> BTreeMap<String, Vec<String>> {
    root.get(container)
        .and_then(|v| v.as_object())
        .and_then(|m| getObjectCaseInsensitive(m, locale))
        .map(extractLineMapFromObj)
        .unwrap_or_default()
}

fn buildVanillaEntries(
    enMap: &BTreeMap<String, Vec<String>>,
    zhMap: &BTreeMap<String, Vec<String>>,
    isPauseQuote: bool,
    filterTrader: bool,
) -> Vec<VanillaDialogueEntry> {
    let mut keys = BTreeSet::new();
    for k in enMap.keys().chain(zhMap.keys()) {
        if !filterTrader || !isTraderOnlyKey(k) {
            keys.insert(k.clone());
        }
    }
    keys.into_iter()
        .map(|key| VanillaDialogueEntry {
            en: lookupLinesCaseInsensitive(enMap, &key),
            zhCn: lookupLinesCaseInsensitive(zhMap, &key),
            key,
            isPauseQuote,
        })
        .collect()
}

fn extractLineMap(val: Option<&Value>) -> BTreeMap<String, Vec<String>> {
    val.and_then(|v| v.as_object()).map(extractLineMapFromObj).unwrap_or_default()
}

fn extractLineMapFromObj(obj: &Map<String, Value>) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for (k, v) in obj {
        let list = parseStringList(v);
        if !list.is_empty() {
            out.insert(k.clone(), list);
        }
    }
    out
}

fn parseStringList(val: &Value) -> Vec<String> {
    match val {
        Value::String(s) if !s.is_empty() => vec![s.clone()],
        Value::Array(arr) => arr
            .iter()
            .filter_map(|item| item.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn lookupLinesCaseInsensitive(map: &BTreeMap<String, Vec<String>>, key: &str) -> Vec<String> {
    map.get(key)
        .or_else(|| map.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v))
        .cloned()
        .unwrap_or_default()
}

#[path = "dialogueCompare.rs"]
mod compare;
use compare::{countAllConfiguredKeys, isEffectiveCustomLines, resolveEffectiveMode};

#[cfg(test)]
#[path = "dialogueTests.rs"]
mod tests;
