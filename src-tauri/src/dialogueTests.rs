// `dialogue.rs` 单元测试：商人键过滤、原版基线判重（EN/zh-CN 不误判为已改）、无损稀疏保存与暂停语录作用域。
#![allow(non_snake_case)]

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

fn tmpDir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "spe_dialogue_{}_{}_{}",
        tag,
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn traderKeyFilterMatchesSkinSyncRules() {
    assert!(isTraderOnlyKey(""));
    assert!(isTraderOnlyKey("traderIntro"));
    assert!(isTraderOnlyKey("TRADER_GREET"));
    assert!(isTraderOnlyKey("buyResponse"));
    assert!(isTraderOnlyKey("sellresponse"));
    assert!(!isTraderOnlyKey("swingresponse"));
    assert!(!isTraderOnlyKey("SwingResponse"));
    assert!(!isTraderOnlyKey("labresponse"));
    assert!(!isTraderOnlyKey("tradeemeet"));
    assert!(!isTraderOnlyKey("bigpain"));
}

#[test]
fn embeddedCatalogLoads88LinesAnd8PauseQuotesWithBilingualText() {
    let catalog = loadVanillaDialogueCatalog(None);
    assert_eq!(catalog.lines.len(), 88);
    assert_eq!(catalog.pauseQuotes.len(), 8);
    assert!(catalog.lines.iter().all(|e| !isTraderOnlyKey(&e.key)));
    let pain = catalog.lines.iter().find(|e| e.key == "bigpain").unwrap();
    assert!(!pain.en.is_empty() && !pain.zhCn.is_empty());
    let normal = catalog.pauseQuotes.iter().find(|e| e.key == "normal").unwrap();
    assert!(!normal.en.is_empty() && !normal.zhCn.is_empty());
}

#[test]
fn vanillaBaselineDialogueIsNotMarkedCustomAndEditsTrackAccurately() {
    let dir = tmpDir("vanilla_baseline");
    let rawExp = crate::embeddedTemplateBytes("dialogue.json").expect("embedded exp dialogue.json");
    fs::write(dir.join("dialogue.json"), &rawExp).unwrap();

    // 1. 原版 exp 基线（EN 根、EN 显式、zh-CN 中文、暂停语录 EN/zh-CN）均不应判为已改。
    let queries = [
        DialogueScopeQuery { scope: DialogueEntryScope::RootLines, species: None, locale: None },
        DialogueScopeQuery { scope: DialogueEntryScope::RootLocale, species: None, locale: Some("en".into()) },
        DialogueScopeQuery { scope: DialogueEntryScope::RootLocale, species: None, locale: Some("zh-CN".into()) },
        DialogueScopeQuery { scope: DialogueEntryScope::PauseQuotes, species: None, locale: None },
        DialogueScopeQuery { scope: DialogueEntryScope::PauseQuotesLocale, species: None, locale: Some("zh-CN".into()) },
    ];
    for q in &queries {
        let sum = queryDialogueSummary(&dir, None, q).expect("query baseline");
        assert_eq!(sum.customEntries, 0, "baseline should have 0 custom entries for {:?}", q);
        assert_eq!(sum.totalCustomLineKeys, 0);
        assert_eq!(sum.totalCustomPauseKeys, 0);
        assert!(sum.entries.iter().all(|e| !e.isCustom && e.customLines.is_empty()));
    }

    // 2. 在 zh-CN 修改 pain 后仅该条标为已改，且改回原版自动移除覆写恢复未改。
    let zhQ = DialogueScopeQuery { scope: DialogueEntryScope::RootLocale, species: None, locale: Some("zh-CN".into()) };
    let removedOnEdit = saveDialogueEntryWithCatalog(&dir, None, &zhQ, "pain", &["自定义痛呼！".into()]).unwrap();
    assert!(!removedOnEdit);
    let afterEdit = queryDialogueSummary(&dir, None, &zhQ).unwrap();
    assert_eq!(afterEdit.customEntries, 1);
    assert_eq!(afterEdit.totalCustomLineKeys, 1);
    let painEntry = afterEdit.entries.iter().find(|e| e.key == "pain").unwrap();
    assert!(painEntry.isCustom);
    assert_eq!(painEntry.customLines, vec!["自定义痛呼！"]);

    let origZh = painEntry.vanillaZhCn.clone();
    let removedOnRevert = saveDialogueEntryWithCatalog(&dir, None, &zhQ, "pain", &origZh).unwrap();
    assert!(removedOnRevert);
    let afterRevert = queryDialogueSummary(&dir, None, &zhQ).unwrap();
    assert_eq!(afterRevert.customEntries, 0);
    assert_eq!(afterRevert.totalCustomLineKeys, 0);

    // 3. 在显式英文 en 分支自定义单条词条，互不干扰。
    let enQ = DialogueScopeQuery { scope: DialogueEntryScope::RootLocale, species: None, locale: Some("en".into()) };
    let removedEn = saveDialogueEntryWithCatalog(&dir, None, &enQ, "pain", &["Custom EN ouch!".into()]).unwrap();
    assert!(!removedEn);
    let enSum = queryDialogueSummary(&dir, None, &enQ).unwrap();
    assert_eq!(enSum.customEntries, 1);
    assert_eq!(
        enSum.entries.iter().find(|e| e.key == "pain").unwrap().customLines,
        vec!["Custom EN ouch!"]
    );
    let zhCheck = queryDialogueSummary(&dir, None, &zhQ).unwrap();
    assert_eq!(zhCheck.customEntries, 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn losslessHeaderAndEntryUpdatesWithSparseDeletionAndNoBom() {
    let dir = tmpDir("lossless");
    let dlgPath = dir.join("dialogue.json");
    fs::write(
        &dlgPath,
        "\u{feff}{\n  \"version\": 1,\n  \"extraAuthorNote\": \"keep-me\",\n  \"lines\": { \"pain\": [\"ouch\"] }\n}\n",
    )
    .unwrap();

    assert_eq!(
        saveDialogueHeader(&dir, DialogueMergeMode::Append, "badhex", "", "").unwrap_err().code,
        "invalid_color"
    );
    saveDialogueHeader(&dir, DialogueMergeMode::Append, "#2FE081", "mno", "blug").expect("save header");

    let rawBytes = fs::read(&dlgPath).unwrap();
    assert!(!rawBytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    let val: Value = serde_json::from_slice(&rawBytes).unwrap();
    assert_eq!(val["extraAuthorNote"], "keep-me");
    assert_eq!(val["mode"], "append");
    assert_eq!(val["textColor"], "#2FE081");
    assert_eq!(val["lines"]["pain"][0], "ouch");

    let charLocaleQuery = DialogueScopeQuery {
        scope: DialogueEntryScope::ByCharLocale,
        species: Some("Milky".into()),
        locale: Some("zh-CN".into()),
    };
    saveDialogueEntry(&dir, &charLocaleQuery, "bigpain", &["好痛！".into(), "   ".into(), "救命！".into()])
        .expect("save entry");

    let summary = queryDialogueSummary(&dir, None, &charLocaleQuery).expect("summary");
    assert!(summary.exists);
    assert_eq!(summary.header.mode, DialogueMergeMode::Append);
    assert_eq!(summary.customEntries, 1);
    assert_eq!(summary.totalCustomLineKeys, 2);
    let bp = summary.entries.iter().find(|e| e.key == "bigpain").unwrap();
    assert!(bp.isCustom && !bp.vanillaEn.is_empty());
    assert_eq!(bp.customLines, vec!["好痛！", "救命！"]);

    saveDialogueEntry(&dir, &charLocaleQuery, "bigpain", &["  ".into()]).expect("sparse delete");
    let afterDel = queryDialogueSummary(&dir, None, &charLocaleQuery).expect("summary after del");
    assert_eq!(afterDel.customEntries, 0);
    assert_eq!(afterDel.totalCustomLineKeys, 1);
    let rawAfter: Value = serde_json::from_str(&fs::read_to_string(&dlgPath).unwrap()).unwrap();
    assert!(rawAfter["byCharacter"]["Milky"]["locales"]["zh-CN"].as_object().unwrap().get("bigpain").is_none());
    assert_eq!(rawAfter["extraAuthorNote"], "keep-me");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pauseQuotesScopeSummaryAndFallbackCatalog() {
    let dir = tmpDir("pause");
    let pqQuery = DialogueScopeQuery {
        scope: DialogueEntryScope::PauseQuotesLocale,
        species: None,
        locale: Some("zh-CN".into()),
    };
    saveDialogueEntry(&dir, &pqQuery, "normal", &["喘口气……".into()]).expect("save pq");
    let summary = queryDialogueSummary(&dir, None, &pqQuery).expect("summary");
    assert_eq!(summary.totalEntries, 8);
    assert_eq!(summary.customEntries, 1);
    assert_eq!(summary.totalCustomPauseKeys, 1);
    assert_eq!(
        summary.entries.iter().find(|e| e.key == "normal").unwrap().customLines,
        vec!["喘口气……"]
    );

    let filtered = parseVanillaCatalogBytes(
        br#"{"lines":{"traderHello":["hi"],"buyResponse":["ok"],"swingresponse":["whoosh"],"labresponse":["beep"]},"pauseQuotes":{"normal":["p"]}}"#,
    );
    let keys: Vec<&str> = filtered.lines.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["labresponse", "swingresponse"]);
    let _ = fs::remove_dir_all(&dir);
}
