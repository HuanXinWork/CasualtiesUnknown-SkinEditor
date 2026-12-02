// 角色台词与暂停语录配置（`dialogue.json`）API 客户端（字段严格对齐 `src-tauri/src/dialogue.rs`）。

import { callApi } from "./index";

export type DialogueMergeMode = "replace" | "append";

export type DialogueEntryScope =
  | "rootLines"
  | "rootLocale"
  | "byCharLines"
  | "byCharLocale"
  | "pauseQuotes"
  | "pauseQuotesLocale";

export interface DialogueHeaderSettings {
  version: number;
  mode: DialogueMergeMode;
  textColor: string;
  fullMouthChars: string;
  underwaterChars: string;
}

export interface DialogueScopeQuery {
  scope: DialogueEntryScope;
  species?: string | null;
  locale?: string | null;
}

export interface DialogueEntrySummary {
  key: string;
  isPauseQuote: boolean;
  isCustom: boolean;
  vanillaEn: string[];
  vanillaZhCn: string[];
  customLines: string[];
}

export interface DialogueSummary {
  exists: boolean;
  header: DialogueHeaderSettings;
  scope: DialogueEntryScope;
  species: string | null;
  locale: string | null;
  totalEntries: number;
  customEntries: number;
  totalCustomLineKeys: number;
  totalCustomPauseKeys: number;
  entries: DialogueEntrySummary[];
}

export interface DialogueEntrySaveResult {
  saved: boolean;
  removed: boolean;
}

export function queryDialogueSummary(
  skinRoot: string,
  skinName: string,
  query: DialogueScopeQuery,
): Promise<DialogueSummary> {
  return callApi<DialogueSummary>("api_queryDialogueSummary", "/api/dialogue/summary", {
    skinRoot,
    skinName,
    query,
  });
}

export function saveDialogueHeader(
  skinRoot: string,
  skinName: string,
  settings: DialogueHeaderSettings,
): Promise<DialogueHeaderSettings> {
  return callApi<DialogueHeaderSettings>(
    "api_saveDialogueHeader",
    "/api/dialogue/header/save",
    { skinRoot, skinName, settings },
  );
}

export function saveDialogueEntry(
  skinRoot: string,
  skinName: string,
  query: DialogueScopeQuery,
  key: string,
  lines: string[],
): Promise<DialogueEntrySaveResult> {
  return callApi<DialogueEntrySaveResult>(
    "api_saveDialogueEntry",
    "/api/dialogue/entry/save",
    { skinRoot, skinName, query, key, lines },
  );
}
