// 台词弹窗右栏单条词条编辑器：中英原话对照（超 6 句自动折叠）与自定义多行编辑。

import type { DialogueEntrySummary } from "../apiClient/dialogue";
import { currentLang, t } from "../i18n";

export interface DialogueEntryEditorCallbacks {
  onSaveEntry(entry: DialogueEntrySummary, lines: string[]): Promise<void>;
  onDirtyChange(dirty: boolean): void;
}

export interface DialogueEntryEditorHandle {
  setEntry(entry: DialogueEntrySummary | null, context: { locale: string; species: string }): void;
  setSaving(saving: boolean): void;
  isDirty(): boolean;
  getDraftLines(): string[];
  discardDraft(): void;
  refreshTexts(): void;
}

const VANILLA_COLLAPSE_LIMIT = 6;
const STYLE_ID = "dialogue-panel-styles";

export function ensureDialogueStyles(): void {
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = STYLE_ID;
  style.textContent =
    `.dp-card{width:min(960px,calc(100vw - 24px));max-width:calc(100vw - 24px);height:min(720px,calc(100vh - 24px));max-height:calc(100vh - 24px);min-width:0;padding:12px 14px;gap:8px;position:relative;overflow:hidden;box-sizing:border-box}` +
    `.dp-top-title{display:flex;align-items:center;justify-content:space-between;gap:8px;flex:none;min-width:0}` +
    `.dp-header-strip{flex:none;display:flex;flex-wrap:wrap;align-items:flex-end;gap:6px 8px;padding:7px 9px;border:1px solid rgba(var(--border-rgb),var(--border-opacity));border-radius:var(--radius-button);background:var(--background);min-width:0;box-sizing:border-box}` +
    `.dp-field{display:flex;flex-direction:column;gap:2px;font-size:11px;min-width:0}` +
    `.dp-field>span{opacity:.78;font-size:10px}.dp-field .input{font-size:11px;padding:3px 6px;box-sizing:border-box}` +
    `.dp-color-preview{padding:3px 8px;border-radius:var(--radius-input);background:#10141c;border:1px solid rgba(255,255,255,.16);font-size:12px;font-weight:500;white-space:nowrap}` +
    `.dp-body{flex:1;min-height:0;min-width:0;display:flex;gap:10px;overflow:hidden}` +
    `.dp-left{flex:0 1 280px;min-width:200px;max-width:300px;min-height:0;display:flex;flex-direction:column;gap:6px;border-right:1px solid rgba(var(--border-rgb),var(--border-opacity));padding-right:10px;overflow:hidden;box-sizing:border-box}` +
    `.dp-right{flex:1 1 0;min-width:0;min-height:0;display:flex;flex-direction:column;overflow:hidden}` +
    `.dp-filter-tabs{display:flex;gap:4px}.dp-filter-tabs .btn{flex:1;padding:3px 4px;font-size:11px;border-color:rgba(var(--border-rgb),var(--border-opacity));white-space:nowrap}` +
    `.dp-filter-tabs .btn.btn-primary{border-color:var(--primary)}` +
    `.dp-entry-list{flex:1;min-height:0;overflow-y:auto;display:flex;flex-direction:column;gap:3px;padding-right:2px}` +
    `.dp-entry-item{text-align:left;width:100%;background:var(--background);color:var(--on-background);border:1px solid rgba(var(--border-rgb),var(--border-opacity));border-radius:var(--radius-input);padding:6px 8px;cursor:pointer;display:flex;flex-direction:column;gap:2px;font:inherit;transition:background-color 100ms ease,border-color 100ms ease}` +
    `.dp-entry-item:hover{background:rgba(var(--border-rgb),.06)}` +
    `.dp-entry-item[data-selected="true"]{background:var(--primary);color:var(--on-primary);border-color:var(--primary)}` +
    `.dp-entry-top{display:flex;align-items:center;gap:4px;font-size:11px}` +
    `.dp-entry-key{font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:1;min-width:0}` +
    `.dp-entry-preview{font-size:11px;opacity:.78;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}` +
    `.dp-entry-item[data-selected="true"] .badge{background:rgba(255,255,255,.18);color:var(--on-primary)}` +
    `.dp-vanilla-box{flex:none;max-height:215px;display:flex;flex-direction:column;gap:4px;padding:7px 9px;border:1px solid rgba(var(--border-rgb),var(--border-opacity));border-radius:var(--radius-button);background:var(--background)}` +
    `.dp-vanilla-list{overflow-y:auto;display:flex;flex-direction:column;gap:4px;font-size:11px}` +
    `.dp-vanilla-row{display:flex;gap:6px;align-items:flex-start;padding-bottom:3px;border-bottom:1px dashed rgba(var(--border-rgb),.12)}` +
    `.dp-vanilla-row:last-child{border-bottom:none;padding-bottom:0}.dp-vanilla-idx{opacity:.55;flex:none;font-size:10px;padding-top:1px}` +
    `.dp-vanilla-texts{flex:1;min-width:0;display:flex;flex-direction:column;gap:1px;word-break:break-word}` +
    `.dp-stats{flex:none;display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:2px 6px;font-size:11px;opacity:.78;padding-top:4px;border-top:1px solid rgba(var(--border-rgb),var(--border-opacity))}` +
    `.dp-confirm-mask{position:absolute;inset:0;z-index:5;background:rgba(0,0,0,.45);border-radius:var(--radius-panel);display:flex;align-items:center;justify-content:center;padding:16px}`;
  document.head.appendChild(style);
}

export function buildUnsavedConfirmMask(dismiss: () => void, onSave: () => Promise<void>, onDiscard: () => void): HTMLElement {
  const mask = document.createElement("div");
  mask.className = "dp-confirm-mask";
  const box = document.createElement("div");
  box.className = "modal-card";
  box.style.maxWidth = "400px";
  const h = document.createElement("div");
  h.style.cssText = "font-size:14px;font-weight:600;";
  h.textContent = t("dialoguePanel.unsavedTitle");
  const desc = document.createElement("div");
  desc.style.cssText = "font-size:12px;opacity:0.82;";
  desc.textContent = t("dialoguePanel.unsavedDesc");
  const btns = document.createElement("div");
  btns.style.cssText = "display:flex;justify-content:flex-end;gap:8px;flex-wrap:wrap;";
  const makeConfirmBtn = (cls: string, text: string, handler: () => void) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = cls;
    b.textContent = text;
    b.addEventListener("click", handler);
    return b;
  };
  btns.append(
    makeConfirmBtn("btn", t("dialoguePanel.unsavedCancel"), dismiss),
    makeConfirmBtn("btn", t("dialoguePanel.unsavedDiscardContinue"), () => { dismiss(); onDiscard(); }),
    makeConfirmBtn("btn btn-primary", t("dialoguePanel.unsavedSaveContinue"), () => { dismiss(); void onSave(); }),
  );
  box.append(h, desc, btns);
  mask.appendChild(box);
  return mask;
}

export function parseDialogueLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((line) => line.replace(/\r$/, ""))
    .filter((line) => line.trim().length > 0);
}

function linesEqual(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

export function createDialogueEntryEditor(
  container: HTMLElement,
  callbacks: DialogueEntryEditorCallbacks,
): DialogueEntryEditorHandle {
  container.innerHTML = "";
  container.style.cssText =
    "display:flex;flex-direction:column;gap:8px;height:100%;min-height:0;overflow:hidden;";

  let currentEntry: DialogueEntrySummary | null = null;
  let currentLocale = "";
  let currentSpecies = "";
  let vanillaExpanded = false;
  let saving = false;
  let lastDirty = false;

  const emptyEl = document.createElement("div");
  emptyEl.style.cssText =
    "flex:1;display:flex;align-items:center;justify-content:center;opacity:0.65;font-size:13px;";

  const bodyEl = document.createElement("div");
  bodyEl.style.cssText =
    "flex:1;min-height:0;display:none;flex-direction:column;gap:8px;overflow:hidden;";

  // 顶部标题与快捷操作栏
  const topRow = document.createElement("div");
  topRow.style.cssText =
    "flex:none;display:flex;align-items:center;gap:6px;flex-wrap:wrap;" +
    "padding-bottom:6px;border-bottom:1px solid rgba(var(--border-rgb),var(--border-opacity));";
  const keyEl = document.createElement("span");
  keyEl.className = "mono";
  keyEl.style.cssText = "font-size:14px;font-weight:700;";
  const typeBadge = document.createElement("span");
  typeBadge.className = "badge";
  const statusBadge = document.createElement("span");
  statusBadge.className = "badge";

  const topActions = document.createElement("div");
  topActions.style.cssText = "margin-left:auto;display:flex;gap:6px;";
  const fillBtn = document.createElement("button");
  fillBtn.type = "button";
  fillBtn.className = "btn";
  fillBtn.style.cssText = "font-size:11px;padding:3px 8px;";
  const restoreBtn = document.createElement("button");
  restoreBtn.type = "button";
  restoreBtn.className = "btn";
  restoreBtn.style.cssText = "font-size:11px;padding:3px 8px;";
  topActions.append(fillBtn, restoreBtn);
  topRow.append(keyEl, typeBadge, statusBadge, topActions);

  // 原版中英对照区
  const vanillaBox = document.createElement("div");
  vanillaBox.className = "dp-vanilla-box";
  const vanillaHeader = document.createElement("div");
  vanillaHeader.style.cssText = "display:flex;align-items:center;justify-content:space-between;gap:6px;";
  const vanillaTitle = document.createElement("span");
  vanillaTitle.style.cssText = "font-size:11px;font-weight:600;opacity:0.78;";
  const expandBtn = document.createElement("button");
  expandBtn.type = "button";
  expandBtn.className = "btn";
  expandBtn.style.cssText = "font-size:11px;padding:1px 7px;border-color:rgba(var(--border-rgb),var(--border-opacity));";
  vanillaHeader.append(vanillaTitle, expandBtn);

  const vanillaList = document.createElement("div");
  vanillaList.className = "dp-vanilla-list";
  vanillaBox.append(vanillaHeader, vanillaList);

  // 自定义台词编辑区
  const editWrap = document.createElement("div");
  editWrap.style.cssText = "flex:1;min-height:110px;display:flex;flex-direction:column;gap:4px;";
  const editHeader = document.createElement("div");
  editHeader.style.cssText = "display:flex;align-items:center;justify-content:space-between;gap:6px;";
  const editTitle = document.createElement("span");
  editTitle.style.cssText = "font-size:11px;font-weight:600;opacity:0.82;";
  const lineCountBadge = document.createElement("span");
  lineCountBadge.className = "badge mono";
  editHeader.append(editTitle, lineCountBadge);

  const textarea = document.createElement("textarea");
  textarea.className = "input";
  textarea.style.cssText =
    "flex:1;min-height:90px;resize:none;line-height:1.5;font-size:12px;box-sizing:border-box;width:100%;";

  const footerRow = document.createElement("div");
  footerRow.style.cssText = "flex:none;display:flex;justify-content:flex-end;gap:8px;padding-top:2px;";
  const discardBtn = document.createElement("button");
  discardBtn.type = "button";
  discardBtn.className = "btn";
  discardBtn.style.cssText = "font-size:12px;padding:4px 12px;";
  const saveBtn = document.createElement("button");
  saveBtn.type = "button";
  saveBtn.className = "btn btn-primary";
  saveBtn.style.cssText = "font-size:12px;padding:4px 14px;";
  footerRow.append(discardBtn, saveBtn);

  editWrap.append(editHeader, textarea);
  bodyEl.append(topRow, vanillaBox, editWrap, footerRow);
  container.append(emptyEl, bodyEl);

  function computeDirty(): boolean {
    if (!currentEntry) return false;
    return !linesEqual(parseDialogueLines(textarea.value), currentEntry.customLines);
  }

  function syncDirtyAndCounts(): void {
    const count = parseDialogueLines(textarea.value).length;
    lineCountBadge.textContent = t("dialoguePanel.lineCountLabel").replace("{n}", String(count));
    const dirty = computeDirty();
    discardBtn.disabled = saving || !dirty;
    saveBtn.disabled = saving || !dirty;
    restoreBtn.disabled = saving || !currentEntry?.isCustom;
    fillBtn.disabled = saving || !hasAnyVanilla(currentEntry);
    if (dirty !== lastDirty) {
      lastDirty = dirty;
      callbacks.onDirtyChange(dirty);
    }
  }

  function renderVanillaList(): void {
    vanillaList.innerHTML = "";
    if (!currentEntry) return;
    const total = Math.max(currentEntry.vanillaEn.length, currentEntry.vanillaZhCn.length);
    if (total === 0) {
      expandBtn.style.display = "none";
      const none = document.createElement("div");
      none.style.cssText = "font-size:11px;opacity:0.65;padding:4px 0;";
      none.textContent = t("dialoguePanel.noVanillaLines");
      vanillaList.appendChild(none);
      return;
    }

    const showLimit = vanillaExpanded || total <= VANILLA_COLLAPSE_LIMIT ? total : VANILLA_COLLAPSE_LIMIT;
    for (let i = 0; i < showLimit; i++) {
      const row = document.createElement("div");
      row.className = "dp-vanilla-row";
      const idxEl = document.createElement("span");
      idxEl.className = "mono dp-vanilla-idx";
      idxEl.textContent = String(i + 1).padStart(2, "0");
      const textCol = document.createElement("div");
      textCol.className = "dp-vanilla-texts";
      const zhLine = currentEntry.vanillaZhCn[i];
      const enLine = currentEntry.vanillaEn[i];
      const preferEn =
        currentLocale.toLowerCase().startsWith("en") ||
        (currentLocale === "" && currentLang() === "en");
      const first = preferEn ? enLine : zhLine;
      const second = preferEn ? zhLine : enLine;
      if (first) {
        const pPrimary = document.createElement("div");
        pPrimary.textContent = first;
        textCol.appendChild(pPrimary);
      }
      if (second) {
        const pSecondary = document.createElement("div");
        pSecondary.style.opacity = first ? "0.72" : "1";
        pSecondary.textContent = second;
        textCol.appendChild(pSecondary);
      }
      row.append(idxEl, textCol);
      vanillaList.appendChild(row);
    }

    if (total > VANILLA_COLLAPSE_LIMIT) {
      expandBtn.style.display = "";
      expandBtn.textContent = vanillaExpanded
        ? t("dialoguePanel.collapseVanilla")
        : t("dialoguePanel.expandVanilla").replace("{n}", String(total));
    } else {
      expandBtn.style.display = "none";
    }
  }

  function refreshStaticTexts(): void {
    emptyEl.textContent = t("dialoguePanel.selectEntryPrompt");
    fillBtn.textContent = t("dialoguePanel.fillVanillaBtn");
    restoreBtn.textContent = t("dialoguePanel.restoreVanillaBtn");
    vanillaTitle.textContent = t("dialoguePanel.vanillaSectionTitle");
    editTitle.textContent = t("dialoguePanel.customSectionTitle");
    textarea.placeholder = t("dialoguePanel.customPlaceholder");
    discardBtn.textContent = t("dialoguePanel.discardBtn");
    saveBtn.textContent = t("dialoguePanel.saveEntryBtn");

    if (!currentEntry) return;
    keyEl.textContent = currentEntry.key;
    const scopeSuffix = !currentEntry.isPauseQuote && currentSpecies ? ` · ${currentSpecies}` : "";
    typeBadge.textContent =
      (currentEntry.isPauseQuote
        ? t("dialoguePanel.tagPauseQuote")
        : t("dialoguePanel.tagCharacterLine")) + scopeSuffix;
    statusBadge.textContent = currentEntry.isCustom
      ? t("dialoguePanel.statusCustom")
      : t("dialoguePanel.statusVanilla");
    statusBadge.className = currentEntry.isCustom ? "badge badge-ok" : "badge";
    renderVanillaList();
    syncDirtyAndCounts();
  }

  expandBtn.addEventListener("click", () => {
    vanillaExpanded = !vanillaExpanded;
    renderVanillaList();
  });

  fillBtn.addEventListener("click", () => {
    if (!currentEntry) return;
    const useZh = currentLocale.toLowerCase().startsWith("zh");
    const lines =
      useZh && currentEntry.vanillaZhCn.length > 0
        ? currentEntry.vanillaZhCn
        : currentEntry.vanillaEn.length > 0
          ? currentEntry.vanillaEn
          : currentEntry.vanillaZhCn;
    if (lines.length === 0) return;
    textarea.value = lines.join("\n");
    textarea.focus();
    syncDirtyAndCounts();
  });

  restoreBtn.addEventListener("click", () => {
    if (!currentEntry || saving) return;
    void callbacks.onSaveEntry(currentEntry, []);
  });

  discardBtn.addEventListener("click", () => {
    if (!currentEntry || saving) return;
    textarea.value = currentEntry.customLines.join("\n");
    syncDirtyAndCounts();
  });

  saveBtn.addEventListener("click", () => {
    if (!currentEntry || saving) return;
    void callbacks.onSaveEntry(currentEntry, parseDialogueLines(textarea.value));
  });

  textarea.addEventListener("input", () => syncDirtyAndCounts());
  textarea.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && !saveBtn.disabled) {
      e.preventDefault();
      saveBtn.click();
    }
  });

  refreshStaticTexts();

  return {
    setEntry(entry, context) {
      const keyChanged =
        currentEntry?.key !== entry?.key ||
        currentEntry?.isPauseQuote !== entry?.isPauseQuote ||
        currentLocale !== context.locale ||
        currentSpecies !== context.species;
      currentEntry = entry;
      currentLocale = context.locale;
      currentSpecies = context.species;
      if (keyChanged) {
        vanillaExpanded = false;
      }
      if (!entry) {
        emptyEl.style.display = "flex";
        bodyEl.style.display = "none";
        textarea.value = "";
        syncDirtyAndCounts();
        return;
      }
      emptyEl.style.display = "none";
      bodyEl.style.display = "flex";
      textarea.value = entry.customLines.join("\n");
      refreshStaticTexts();
    },
    setSaving(nextSaving) {
      saving = nextSaving;
      textarea.disabled = nextSaving;
      syncDirtyAndCounts();
    },
    isDirty() {
      return computeDirty();
    },
    getDraftLines() {
      return parseDialogueLines(textarea.value);
    },
    discardDraft() {
      textarea.value = currentEntry ? currentEntry.customLines.join("\n") : "";
      syncDirtyAndCounts();
    },
    refreshTexts() {
      refreshStaticTexts();
    },
  };
}

function hasAnyVanilla(entry: DialogueEntrySummary | null): boolean {
  if (!entry) return false;
  return entry.vanillaEn.length > 0 || entry.vanillaZhCn.length > 0;
}
