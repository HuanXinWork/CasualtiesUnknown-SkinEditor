// 角色台词与暂停语录（dialogue.json）独立居中宽屏编辑弹窗。

import {
  queryDialogueSummary,
  saveDialogueEntry,
  saveDialogueHeader,
  type DialogueEntrySummary,
  type DialogueHeaderSettings,
  type DialogueMergeMode,
  type DialogueScopeQuery,
} from "../apiClient/dialogue";
import { currentLang, subscribeLang, t } from "../i18n";
import { bumpDialogueVersion, sessionStore } from "../stateStore";
import { showToast } from "../toast";
import { buildUnsavedConfirmMask, createDialogueEntryEditor, ensureDialogueStyles } from "./entryEditor";

type FilterTab = "all" | "custom" | "lines" | "pause";
type LocaleBranch = "" | "en" | "zh-CN";

const SPECIES_OPTIONS = ["Experiment", "Milky", "Dune"] as const;
const HEX_COLOR_RE = /^$|^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;
const TAB_KEYS: Array<[FilterTab, string]> = [
  ["all", "dialoguePanel.tabAll"],
  ["custom", "dialoguePanel.tabCustom"],
  ["lines", "dialoguePanel.tabLines"],
  ["pause", "dialoguePanel.tabPause"],
];

let activeOverlay: HTMLElement | null = null;

function buildScopeQueries(species: string, locale: LocaleBranch): { linesQuery: DialogueScopeQuery; pauseQuery: DialogueScopeQuery } {
  const hasLoc = locale.length > 0;
  const linesQuery: DialogueScopeQuery = species
    ? hasLoc ? { scope: "byCharLocale", species, locale } : { scope: "byCharLines", species }
    : hasLoc ? { scope: "rootLocale", locale } : { scope: "rootLines" };
  const pauseQuery: DialogueScopeQuery = hasLoc ? { scope: "pauseQuotesLocale", locale } : { scope: "pauseQuotes" };
  return { linesQuery, pauseQuery };
}

function preferZhForBranch(locale: LocaleBranch): boolean {
  if (locale === "zh-CN") return true;
  if (locale === "en") return false;
  return currentLang() === "zh";
}

export function openDialogueModal(skinRoot = "data/skin"): void {
  const skinName = sessionStore.getState().currentSkinName;
  if (!skinName) {
    showToast(t("dialoguePanel.noSkin"), "warn");
    return;
  }
  if (activeOverlay) return;
  const activeSkin: string = skinName;
  ensureDialogueStyles();

  let scopeSpecies = "";
  let scopeLocale: LocaleBranch = currentLang() === "zh" ? "zh-CN" : "";
  let filterTab: FilterTab = "all";
  let searchText = "";
  let entries: DialogueEntrySummary[] = [];
  let selectedKey: { key: string; isPauseQuote: boolean } | null = null;
  let savedHeader: DialogueHeaderSettings = { version: 1, mode: "replace", textColor: "", fullMouthChars: "", underwaterChars: "" };
  let loadSeq = 0;
  let saving = false;
  let confirmMask: HTMLElement | null = null;

  const overlay = el("div", "modal-mask");
  overlay.dataset.modalOpen = "true";
  const card = el("div", "modal-card dp-card");
  card.addEventListener("click", (e) => e.stopPropagation());

  const titleBar = el("div", "dp-top-title");
  const titleLeft = el("div", "", "display:flex;align-items:center;gap:8px;");
  const titleEl = el("h3", "", "margin:0;font-size:15px;");
  titleLeft.append(titleEl, makeBadge("badge mono", activeSkin));
  const closeBtn = makeBtn("btn", "font-size:12px;padding:3px 10px;");
  titleBar.append(titleLeft, closeBtn);

  const headerStrip = el("div", "dp-header-strip");
  const modeWrap = wrapField(el("select", "input"));
  const scopeWrap = wrapField(el("select", "input"));
  const localeWrap = wrapField(el("select", "input"));
  const modeSelect = modeWrap.control as HTMLSelectElement;
  const scopeSelect = scopeWrap.control as HTMLSelectElement;
  const localeSelect = localeWrap.control as HTMLSelectElement;

  const colorControls = el("div", "", "display:flex;align-items:center;gap:4px;");
  const colorPicker = el("input", "", "width:26px;height:24px;padding:0;border:1px solid rgba(var(--border-rgb),var(--border-opacity));border-radius:var(--radius-input);background:var(--background);cursor:pointer;");
  colorPicker.type = "color";
  colorPicker.value = "#ffffff";
  const colorHexInput = makeMonoInput("76px", "#RRGGBB");
  const colorClearBtn = makeBtn("btn", "font-size:11px;padding:2px 6px;");
  const colorPreview = el("span", "dp-color-preview");
  colorControls.append(colorPicker, colorHexInput, colorClearBtn, colorPreview);
  const colorWrap = wrapField(colorControls);

  const fullMouthWrap = wrapField(makeMonoInput("68px"));
  const underwaterWrap = wrapField(makeMonoInput("68px"));
  const fullMouthInput = fullMouthWrap.control as HTMLInputElement;
  const underwaterInput = underwaterWrap.control as HTMLInputElement;
  const saveHeaderBtn = makeBtn("btn btn-primary", "font-size:11px;padding:4px 10px;margin-left:auto;");
  headerStrip.append(modeWrap.root, scopeWrap.root, localeWrap.root, colorWrap.root, fullMouthWrap.root, underwaterWrap.root, saveHeaderBtn);

  const body = el("div", "dp-body");
  const leftPane = el("div", "dp-left");
  const searchInput = el("input", "input", "width:100%;box-sizing:border-box;font-size:12px;");
  searchInput.type = "search";

  const tabBar = el("div", "dp-filter-tabs");
  const tabBtns = new Map<FilterTab, HTMLButtonElement>();
  for (const [tabId] of TAB_KEYS) {
    const btn = makeBtn("btn", "");
    btn.addEventListener("click", () => {
      filterTab = tabId;
      renderTabStates();
      renderEntryList();
    });
    tabBtns.set(tabId, btn);
    tabBar.appendChild(btn);
  }

  const listEl = el("div", "dp-entry-list");
  const statsEl = el("div", "dp-stats");
  const statsCountEl = el("span");
  const statsNoteEl = el("span", "", "font-size:10px;");
  statsEl.append(statsCountEl, statsNoteEl);
  leftPane.append(searchInput, tabBar, listEl, statsEl);

  const rightPane = el("div", "dp-right");
  const entryEditor = createDialogueEntryEditor(rightPane, {
    onSaveEntry: async (entry, lines) => { await handleSaveEntry(entry, lines); },
    onDirtyChange: () => {},
  });

  body.append(leftPane, rightPane);
  card.append(titleBar, headerStrip, body);
  overlay.appendChild(card);
  document.body.appendChild(overlay);
  activeOverlay = overlay;

  const isHeaderDirty = (): boolean =>
    modeSelect.value !== savedHeader.mode ||
    colorHexInput.value.trim() !== savedHeader.textColor ||
    fullMouthInput.value !== savedHeader.fullMouthChars ||
    underwaterInput.value !== savedHeader.underwaterChars;

  function syncColorWidgets(): void {
    const raw = colorHexInput.value.trim();
    colorHexInput.style.borderColor = HEX_COLOR_RE.test(raw) ? "" : "var(--danger-color)";
    const validColor = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(raw);
    colorPicker.value = validColor ? raw.slice(0, 7) : "#ffffff";
    colorPreview.style.color = validColor ? raw : "#ffffff";
  }

  function renderSelectOptions(): void {
    const prevMode = modeSelect.value || savedHeader.mode;
    modeSelect.innerHTML = "";
    modeSelect.add(new Option(t("dialoguePanel.modeReplace"), "replace"));
    modeSelect.add(new Option(t("dialoguePanel.modeAppend"), "append"));
    modeSelect.value = prevMode === "append" ? "append" : "replace";
    scopeSelect.innerHTML = "";
    scopeSelect.add(new Option(t("dialoguePanel.scopeGlobal"), ""));
    for (const sp of SPECIES_OPTIONS) scopeSelect.add(new Option(sp, sp));
    scopeSelect.value = scopeSpecies;
    localeSelect.innerHTML = "";
    localeSelect.add(new Option(t("dialoguePanel.langDefault"), ""));
    localeSelect.add(new Option(t("dialoguePanel.langEn"), "en"));
    localeSelect.add(new Option(t("dialoguePanel.langZhCn"), "zh-CN"));
    localeSelect.value = scopeLocale;
  }

  function renderTabStates(): void {
    for (const [tabId, key] of TAB_KEYS) {
      const btn = tabBtns.get(tabId);
      if (!btn) continue;
      btn.textContent = t(key);
      btn.classList.toggle("btn-primary", filterTab === tabId);
    }
  }

  const renderStats = (): void => {
    const customCount = entries.filter((e) => e.isCustom).length;
    statsCountEl.textContent = t("dialoguePanel.statsSummary")
      .replace("{custom}", String(customCount))
      .replace("{total}", String(entries.length));
  };

  function applyTexts(): void {
    titleEl.textContent = t("dialoguePanel.title");
    closeBtn.textContent = t("dialoguePanel.close");
    modeWrap.label.textContent = t("dialoguePanel.modeLabel");
    scopeWrap.label.textContent = t("dialoguePanel.scopeLabel");
    localeWrap.label.textContent = t("dialoguePanel.langLabel");
    colorWrap.label.textContent = t("dialoguePanel.colorLabel");
    colorClearBtn.textContent = t("dialoguePanel.colorClear");
    colorPreview.textContent = t("dialoguePanel.colorPreviewSample");
    fullMouthWrap.label.textContent = t("dialoguePanel.fullMouthLabel");
    underwaterWrap.label.textContent = t("dialoguePanel.underwaterLabel");
    saveHeaderBtn.textContent = t("dialoguePanel.saveHeaderBtn");
    searchInput.placeholder = t("dialoguePanel.searchPlaceholder");
    statsNoteEl.textContent = t("dialoguePanel.traderFilteredNote");
    renderSelectOptions();
    renderTabStates();
    renderStats();
    renderEntryList();
    entryEditor.refreshTexts();
  }

  function renderEntryList(): void {
    listEl.innerHTML = "";
    const q = searchText.trim().toLowerCase();
    const filtered = entries.filter((item) => {
      if (filterTab === "custom" && !item.isCustom) return false;
      if (filterTab === "lines" && item.isPauseQuote) return false;
      if (filterTab === "pause" && !item.isPauseQuote) return false;
      if (!q) return true;
      return (
        item.key.toLowerCase().includes(q) ||
        item.vanillaEn.some((s) => s.toLowerCase().includes(q)) ||
        item.vanillaZhCn.some((s) => s.toLowerCase().includes(q)) ||
        item.customLines.some((s) => s.toLowerCase().includes(q))
      );
    });
    if (filtered.length === 0) {
      const empty = el("div", "", "padding:16px 8px;text-align:center;opacity:0.65;font-size:12px;");
      empty.textContent = entries.length === 0 ? t("dialoguePanel.loading") : t("dialoguePanel.emptyList");
      listEl.appendChild(empty);
      return;
    }

    for (const item of filtered) {
      const btn = el("button", "dp-entry-item");
      btn.type = "button";
      const isSel = selectedKey?.key === item.key && selectedKey?.isPauseQuote === item.isPauseQuote;
      btn.dataset.selected = isSel ? "true" : "false";
      const top = el("div", "dp-entry-top");
      top.appendChild(makeBadge("dp-entry-key mono", item.key));
      if (item.isPauseQuote) top.appendChild(makeBadge("badge", t("dialoguePanel.badgePauseShort")));
      if (item.isCustom) top.appendChild(makeBadge("badge badge-ok", t("dialoguePanel.badgeCustomShort")));
      const lineLen = item.isCustom ? item.customLines.length : Math.max(item.vanillaEn.length, item.vanillaZhCn.length);
      const countSpan = makeBadge("mono", t("dialoguePanel.lineCountLabel").replace("{n}", String(lineLen)));
      countSpan.style.cssText = "font-size:10px;opacity:0.72;flex:none;background:none;padding:0;";
      top.appendChild(countSpan);

      const preview = el("div", "dp-entry-preview");
      const wantZh = preferZhForBranch(scopeLocale);
      preview.textContent =
        item.customLines[0] ??
        (wantZh ? item.vanillaZhCn[0] ?? item.vanillaEn[0] ?? "" : item.vanillaEn[0] ?? item.vanillaZhCn[0] ?? "");
      btn.append(top, preview);
      btn.addEventListener("click", () => { if (!isSel) guardEntryDraft(() => selectEntry(item)); });
      listEl.appendChild(btn);
    }
  }

  function selectEntry(item: DialogueEntrySummary | null): void {
    selectedKey = item ? { key: item.key, isPauseQuote: item.isPauseQuote } : null;
    entryEditor.setEntry(item, { locale: scopeLocale, species: scopeSpecies });
    renderEntryList();
  }

  async function loadAllSummaries(preserveSelection = true): Promise<void> {
    const seq = ++loadSeq;
    const { linesQuery, pauseQuery } = buildScopeQueries(scopeSpecies, scopeLocale);
    try {
      const [linesSum, pauseSum] = await Promise.all([
        queryDialogueSummary(skinRoot, activeSkin, linesQuery),
        queryDialogueSummary(skinRoot, activeSkin, pauseQuery),
      ]);
      if (seq !== loadSeq) return;
      savedHeader = linesSum.header;
      modeSelect.value = savedHeader.mode;
      colorHexInput.value = savedHeader.textColor;
      fullMouthInput.value = savedHeader.fullMouthChars;
      underwaterInput.value = savedHeader.underwaterChars;
      syncColorWidgets();
      entries = [...linesSum.entries, ...pauseSum.entries];
      renderStats();
      const nextSel =
        (preserveSelection && selectedKey && entries.find((e) => e.key === selectedKey!.key && e.isPauseQuote === selectedKey!.isPauseQuote)) ||
        entries[0] ||
        null;
      selectEntry(nextSel);
    } catch (e) {
      if (seq !== loadSeq) return;
      console.warn("[dialoguePanel] queryDialogueSummary failed", e);
      showToast(`${t("dialoguePanel.loadFailed")}: ${(e as { message?: string })?.message ?? String(e)}`, "error");
    }
  }

  async function handleSaveHeader(): Promise<boolean> {
    const color = colorHexInput.value.trim();
    if (!HEX_COLOR_RE.test(color)) {
      syncColorWidgets();
      showToast(t("dialoguePanel.invalidColor"), "error");
      return false;
    }
    saving = true;
    saveHeaderBtn.disabled = true;
    try {
      savedHeader = await saveDialogueHeader(skinRoot, activeSkin, {
        version: savedHeader.version || 1,
        mode: modeSelect.value as DialogueMergeMode,
        textColor: color,
        fullMouthChars: fullMouthInput.value,
        underwaterChars: underwaterInput.value,
      });
      colorHexInput.value = savedHeader.textColor;
      syncColorWidgets();
      bumpDialogueVersion();
      showToast(t("dialoguePanel.headerSaved"), "info");
      return true;
    } catch (e) {
      console.warn("[dialoguePanel] saveDialogueHeader failed", e);
      showToast((e as { message?: string })?.message ?? String(e), "error");
      return false;
    } finally {
      saving = false;
      saveHeaderBtn.disabled = false;
    }
  }

  async function handleSaveEntry(entry: DialogueEntrySummary, lines: string[]): Promise<boolean> {
    if (saving) return false;
    saving = true;
    entryEditor.setSaving(true);
    const { linesQuery, pauseQuery } = buildScopeQueries(scopeSpecies, scopeLocale);
    try {
      const res = await saveDialogueEntry(skinRoot, activeSkin, entry.isPauseQuote ? pauseQuery : linesQuery, entry.key, lines);
      bumpDialogueVersion();
      await loadAllSummaries(true);
      showToast(t(res.removed ? "dialoguePanel.entryRestored" : "dialoguePanel.entrySaved").replace("{key}", entry.key), "info");
      return true;
    } catch (e) {
      console.warn("[dialoguePanel] saveDialogueEntry failed", e);
      showToast((e as { message?: string })?.message ?? String(e), "error");
      return false;
    } finally {
      saving = false;
      entryEditor.setSaving(false);
    }
  }

  const getActiveEntry = () => entries.find((e) => selectedKey && e.key === selectedKey.key && e.isPauseQuote === selectedKey.isPauseQuote);

  function showUnsavedConfirm(onSave: () => Promise<void>, onDiscard: () => void): void {
    if (confirmMask) return;
    const mask = buildUnsavedConfirmMask(() => { mask.remove(); if (confirmMask === mask) confirmMask = null; }, onSave, onDiscard);
    card.appendChild(mask);
    confirmMask = mask;
  }

  function guardEntryDraft(onProceed: () => void): void {
    if (!entryEditor.isDirty()) { onProceed(); return; }
    const item = getActiveEntry();
    showUnsavedConfirm(
      async () => { if (!item || (await handleSaveEntry(item, entryEditor.getDraftLines()))) onProceed(); },
      () => { entryEditor.discardDraft(); onProceed(); },
    );
  }

  function attemptClose(): void {
    const entryDirty = entryEditor.isDirty();
    const headerDirty = isHeaderDirty();
    if (!entryDirty && !headerDirty) { closeModal(); return; }
    const item = getActiveEntry();
    showUnsavedConfirm(
      async () => {
        if (headerDirty && !(await handleSaveHeader())) return;
        if (entryDirty && item && !(await handleSaveEntry(item, entryEditor.getDraftLines()))) return;
        closeModal();
      },
      closeModal,
    );
  }

  function closeModal(): void {
    if (activeOverlay === overlay) activeOverlay = null;
    document.removeEventListener("keydown", onKeyDown, true);
    unsubLang();
    overlay.remove();
  }

  function onKeyDown(e: KeyboardEvent): void {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (confirmMask) { confirmMask.remove(); confirmMask = null; return; }
    attemptClose();
  }

  colorPicker.addEventListener("input", () => { colorHexInput.value = colorPicker.value.toUpperCase(); syncColorWidgets(); });
  colorHexInput.addEventListener("input", syncColorWidgets);
  colorClearBtn.addEventListener("click", () => { colorHexInput.value = ""; syncColorWidgets(); });
  saveHeaderBtn.addEventListener("click", () => void handleSaveHeader());
  scopeSelect.addEventListener("change", () => {
    const nextVal = scopeSelect.value;
    scopeSelect.value = scopeSpecies;
    guardEntryDraft(() => { scopeSpecies = nextVal; scopeSelect.value = nextVal; void loadAllSummaries(true); });
  });
  localeSelect.addEventListener("change", () => {
    const raw = localeSelect.value;
    const nextVal: LocaleBranch = raw === "zh-CN" ? "zh-CN" : raw === "en" ? "en" : "";
    localeSelect.value = scopeLocale;
    guardEntryDraft(() => { scopeLocale = nextVal; localeSelect.value = nextVal; void loadAllSummaries(true); });
  });
  searchInput.addEventListener("input", () => { searchText = searchInput.value; renderEntryList(); });
  closeBtn.addEventListener("click", attemptClose);
  overlay.addEventListener("click", (e) => { if (e.target === overlay) attemptClose(); });
  document.addEventListener("keydown", onKeyDown, true);

  const unsubLang = subscribeLang(applyTexts);
  applyTexts();
  void loadAllSummaries(false);
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = "", css = ""): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (css) node.style.cssText = css;
  return node;
}

const makeMonoInput = (width: string, placeholder = ""): HTMLInputElement => {
  const inp = el("input", "input mono", `width:${width};`);
  inp.type = "text";
  if (placeholder) inp.placeholder = placeholder;
  return inp;
};

const makeBtn = (cls: string, css: string): HTMLButtonElement => {
  const btn = el("button", cls, css);
  btn.type = "button";
  return btn;
};

const makeBadge = (cls: string, text: string): HTMLSpanElement => {
  const span = el("span", cls);
  span.textContent = text;
  return span;
};

function wrapField<T extends HTMLElement>(control: T): { root: HTMLElement; label: HTMLSpanElement; control: T } {
  const root = el("label", "dp-field");
  const label = el("span");
  root.append(label, control);
  return { root, label, control };
}
