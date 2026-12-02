// 右侧医疗面板配置与一键生成卡片（挂于 #app-sidebar-right 调色盘下方，适配 280px 宽栏）。

import {
  generateWoundViewAssets, resetWoundViewToExp, saveWoundViewConfig, suggestWoundPanelColors,
  type ApiError, type WoundViewConfig, type WoundViewSection,
} from "../apiClient";
import { bumpPartListVersion, bumpWoundViewVersion, sessionStore } from "../stateStore";
import { guardUnsavedCurrentPart } from "../partPanel/partSwitchGuard";
import { subscribeLang, t } from "../i18n";
import { showToast } from "../toast";
import {
  DEFAULT_WOUND_COLORS, fmtWoundText, getWoundState, isValidHexColor, isWoundViewSelection,
  loadComposite, loadWoundConfigIntoCache, setConfigLocal, subscribeWoundState, WOUND_SPECIES_LIST,
} from "./sharedCache";

type ColorFieldKey = "panelColor" | "panelAccentColor" | "panelTextColor" | "panelCritTextColor";
type SaveStatus = "idle" | "saving" | "saved" | "failed";
interface ColorPreset { id: string; panelColor: string; panelAccentColor: string; panelTextColor: string; panelCritTextColor: string; }

const COLOR_FIELDS: readonly ColorFieldKey[] = ["panelColor", "panelAccentColor", "panelTextColor", "panelCritTextColor"];
const COLOR_PRESETS: readonly ColorPreset[] = [
  { id: "stockGreen", panelColor: "#2D4230", panelAccentColor: "#2FE081", panelTextColor: "#18B93B", panelCritTextColor: "#FF0008" },
  { id: "glacierBlue", panelColor: "#172E40", panelAccentColor: "#56DCFF", panelTextColor: "#8CE8FF", panelCritTextColor: "#FF4A6E" },
  { id: "amberGold", panelColor: "#3A2C16", panelAccentColor: "#FFB84D", panelTextColor: "#FFD88A", panelCritTextColor: "#FF3B4E" },
  { id: "deepFoxPurple", panelColor: "#2C1D3D", panelAccentColor: "#C07BFF", panelTextColor: "#E0B8FF", panelCritTextColor: "#FF4B72" },
  { id: "sakuraPink", panelColor: "#3D202C", panelAccentColor: "#FF85B3", panelTextColor: "#FFC2DA", panelCritTextColor: "#FFE047" },
  { id: "tacticalGray", panelColor: "#24292E", panelAccentColor: "#9AA8B6", panelTextColor: "#D0D9E2", panelCritTextColor: "#FF4757" },
  { id: "bloodMoonRed", panelColor: "#38161A", panelAccentColor: "#FF5263", panelTextColor: "#FF9CA6", panelCritTextColor: "#FFD93D" },
];

const PANEL_HTML =
  `<div style="display:flex;align-items:center;justify-content:flex-end;min-height:0;"><span data-role="title" hidden></span><span data-role="status" style="font-size:11px;font-weight:400;opacity:0.75;"></span></div>` +
  `<label style="display:flex;align-items:center;gap:6px;"><span data-role="species-lbl" style="flex:none;font-size:11px;opacity:0.82;"></span>` +
  `<select class="input" data-role="species-sel" style="flex:1;min-width:0;padding:3px 6px;font-size:12px;">` +
  WOUND_SPECIES_LIST.map((sp) => `<option value="${sp}">${sp}</option>`).join("") +
  `</select></label>` +
  `<div data-role="autogen-title" style="font-size:11px;font-weight:600;opacity:0.75;margin-top:2px;"></div>` +
  `<div style="display:flex;flex-direction:column;gap:5px;">` +
  `<button type="button" class="btn" data-role="gen-btn" style="width:100%;text-align:left;padding:4px 8px;font-size:11px;"></button>` +
  `<button type="button" class="btn" data-role="match-btn" style="width:100%;text-align:left;padding:4px 8px;font-size:11px;"></button>` +
  `<button type="button" class="btn" data-role="reset-btn" style="width:100%;text-align:left;padding:4px 8px;font-size:11px;"></button>` +
  `</div>` +
  `<div data-role="colors-title" style="font-size:11px;font-weight:600;opacity:0.75;margin-top:2px;"></div>` +
  `<div style="display:flex;flex-direction:column;gap:4px;">` +
  COLOR_FIELDS.map(
    (f) =>
      `<div style="display:flex;align-items:center;gap:6px;">` +
      `<span data-color-lbl="${f}" style="flex:1;min-width:0;font-size:11px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;"></span>` +
      `<input type="color" data-color-picker="${f}" style="width:26px;height:22px;padding:0;border:1px solid rgba(var(--border-rgb),var(--border-opacity));border-radius:var(--radius-input);background:var(--background);cursor:pointer;flex:none;">` +
      `<input type="text" maxlength="7" class="input mono" data-color-hex="${f}" style="width:74px;padding:2px 6px;font-size:11px;flex:none;"></div>`,
  ).join("") +
  `</div>` +
  `<div data-role="presets-lbl" style="font-size:11px;opacity:0.75;"></div>` +
  `<div style="display:flex;flex-wrap:wrap;gap:4px;">` +
  COLOR_PRESETS.map(
    (p) =>
      `<button type="button" class="btn" data-preset="${p.id}" style="display:inline-flex;align-items:center;gap:4px;padding:2px 6px;font-size:10px;border-color:rgba(var(--border-rgb),0.26);">` +
      `<span style="width:10px;height:10px;border-radius:2px;flex:none;background:${p.panelColor};border:1.5px solid ${p.panelAccentColor};box-sizing:border-box;"></span><span></span></button>`,
  ).join("") +
  `</div>` +
  `<div data-role="display-title" style="font-size:11px;font-weight:600;opacity:0.75;margin-top:2px;"></div>` +
  `<label style="display:flex;align-items:center;gap:6px;cursor:pointer;user-select:none;font-size:11px;"><input type="checkbox" data-role="tint-cb"><span data-role="tint-txt"></span></label>` +
  `<label style="display:flex;flex-direction:column;gap:2px;"><span data-role="en-lbl" style="font-size:11px;opacity:0.8;"></span><input type="text" class="input" data-role="en-in" style="padding:3px 6px;font-size:11px;"></label>` +
  `<label style="display:flex;flex-direction:column;gap:2px;"><span data-role="zh-lbl" style="font-size:11px;opacity:0.8;"></span><input type="text" class="input" data-role="zh-in" style="padding:3px 6px;font-size:11px;"></label>`;

function cloneConfig(cfg: WoundViewConfig | null): WoundViewConfig {
  return cfg ? structuredClone(cfg) : { version: 1, coloredMuscleDamageTint: true };
}

function toPickerHex(raw: string | undefined, fallback: string): string {
  const s = raw?.trim() ?? "";
  if (/^#[0-9a-fA-F]{6}$/.test(s)) return s;
  if (/^#[0-9a-fA-F]{8}$/.test(s)) return s.slice(0, 7);
  return fallback;
}

function readLocaleZh(locales: WoundViewConfig["locales"]): string {
  if (!locales) return "";
  for (const [k, v] of Object.entries(locales)) {
    const kl = k.toLowerCase();
    if (kl === "zh" || kl === "zh-cn" || kl === "zh_cn") return v?.speciesLabel ?? "";
  }
  return "";
}

function openResetConfirmModal(onConfirm: () => void): void {
  const mask = document.createElement("div");
  mask.className = "modal-mask";
  mask.dataset.modalOpen = "true";
  mask.innerHTML =
    `<div class="modal-card" style="max-width:380px;">` +
    `<div style="font-weight:600;font-size:14px;" data-r="t"></div>` +
    `<div style="opacity:0.82;line-height:1.5;font-size:12px;" data-r="d"></div>` +
    `<div style="display:flex;justify-content:flex-end;gap:8px;">` +
    `<button type="button" class="btn" data-r="c"></button>` +
    `<button type="button" class="btn btn-primary" data-r="ok"></button></div></div>`;
  mask.querySelector('[data-r="t"]')!.textContent = t("woundView.config.resetConfirmTitle");
  mask.querySelector('[data-r="d"]')!.textContent = t("woundView.config.resetConfirmDesc");
  const cancelBtn = mask.querySelector<HTMLButtonElement>('[data-r="c"]')!;
  const okBtn = mask.querySelector<HTMLButtonElement>('[data-r="ok"]')!;
  cancelBtn.textContent = t("woundView.config.resetConfirmCancel");
  okBtn.textContent = t("woundView.config.resetConfirmOk");
  document.body.appendChild(mask);

  const close = (): void => { document.removeEventListener("keydown", onKey, true); mask.remove(); };
  const onKey = (e: KeyboardEvent): void => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); } };
  cancelBtn.addEventListener("click", close);
  mask.addEventListener("mousedown", (e) => { if (e.target === mask) close(); });
  okBtn.addEventListener("click", () => { close(); onConfirm(); });
  document.addEventListener("keydown", onKey, true);
}

export function mountWoundConfigPanel(container: HTMLElement, skinRoot: string): () => void {
  const root = document.createElement("div");
  root.className = "panel wound-config-panel";
  root.style.cssText = "display:none;flex:0 0 auto;flex-direction:column;gap:8px;padding:8px 10px;font-size:12px;box-sizing:border-box;width:100%;";
  root.innerHTML = PANEL_HTML;
  container.appendChild(root);

  const q = <T extends HTMLElement>(role: string): T => root.querySelector<T>(`[data-role="${role}"]`)!;
  const titleText = q<HTMLSpanElement>("title");
  const statusEl = q<HTMLSpanElement>("status");
  const speciesLbl = q<HTMLSpanElement>("species-lbl");
  const speciesSel = q<HTMLSelectElement>("species-sel");
  const autoGenTitle = q<HTMLDivElement>("autogen-title");
  const genBtn = q<HTMLButtonElement>("gen-btn");
  const matchBtn = q<HTMLButtonElement>("match-btn");
  const resetBtn = q<HTMLButtonElement>("reset-btn");
  const colorsTitle = q<HTMLDivElement>("colors-title");
  const presetsLbl = q<HTMLDivElement>("presets-lbl");
  const displayTitle = q<HTMLDivElement>("display-title");
  const tintCb = q<HTMLInputElement>("tint-cb");
  const tintTxt = q<HTMLSpanElement>("tint-txt");
  const enLbl = q<HTMLSpanElement>("en-lbl");
  const enInput = q<HTMLInputElement>("en-in");
  const zhLbl = q<HTMLSpanElement>("zh-lbl");
  const zhInput = q<HTMLInputElement>("zh-in");

  const colorInputs = new Map(
    COLOR_FIELDS.map((f) => [
      f,
      {
        label: root.querySelector<HTMLSpanElement>(`[data-color-lbl="${f}"]`)!,
        picker: root.querySelector<HTMLInputElement>(`[data-color-picker="${f}"]`)!,
        hex: root.querySelector<HTMLInputElement>(`[data-color-hex="${f}"]`)!,
      },
    ]),
  );

  let currentSkin: string | null = null;
  let saveTimer: number | null = null;
  let statusTimer: number | null = null;
  let saveStatus: SaveStatus = "idle";
  let actionBusy = false;

  const activeSpecies = (): string => sessionStore.getState().woundSpecies.trim();

  function setStatus(next: SaveStatus): void {
    saveStatus = next;
    if (statusTimer !== null) { window.clearTimeout(statusTimer); statusTimer = null; }
    if (next === "saved" || next === "failed") {
      statusTimer = window.setTimeout(() => { saveStatus = "idle"; statusTimer = null; renderStatus(); }, 1800);
    }
    renderStatus();
  }

  function renderStatus(): void {
    const map: Record<SaveStatus, [string, string]> = {
      idle: ["", ""],
      saving: [t("woundView.config.saving"), ""],
      saved: [t("woundView.config.saved"), "var(--ok-color)"],
      failed: [t("woundView.config.saveFailed"), "var(--danger-color)"],
    };
    const [text, color] = map[saveStatus];
    statusEl.textContent = text;
    statusEl.style.color = color;
  }

  function flushPendingSave(): void {
    if (saveTimer === null) return;
    window.clearTimeout(saveTimer);
    saveTimer = null;
    const skin = currentSkin, cfg = getWoundState().config;
    if (!skin || !cfg) return;
    void saveWoundViewConfig(skinRoot, skin, cloneConfig(cfg)).catch((e) => console.warn("[woundConfig] flush failed", e));
  }

  function persistConfigNow(cfg: WoundViewConfig): void {
    const skin = currentSkin;
    if (!skin) return;
    setStatus("saving");
    void saveWoundViewConfig(skinRoot, skin, cloneConfig(cfg))
      .then((saved) => { if (currentSkin === skin) { setConfigLocal(saved, skin); setStatus("saved"); } })
      .catch((err: ApiError) => {
        if (currentSkin === skin) setStatus("failed");
        showToast(err?.message ?? String(err), "error");
      });
  }

  function scheduleSave(): void {
    if (!currentSkin) return;
    if (saveTimer !== null) window.clearTimeout(saveTimer);
    const targetSkin = currentSkin;
    saveTimer = window.setTimeout(() => {
      saveTimer = null;
      if (currentSkin !== targetSkin) return;
      const cfg = getWoundState().config;
      if (cfg) persistConfigNow(cfg);
    }, 300);
  }

  function mutateActiveScope(
    mutator: (target: WoundViewSection, cfg: WoundViewConfig, isRoot: boolean) => void,
    immediate = false,
  ): void {
    if (!currentSkin) return;
    const cfg = cloneConfig(getWoundState().config);
    const sp = activeSpecies();
    if (!sp) {
      mutator(cfg, cfg, true);
    } else {
      cfg.byCharacter = cfg.byCharacter ?? {};
      cfg.byCharacter[sp] = cfg.byCharacter[sp] ?? {};
      mutator(cfg.byCharacter[sp], cfg, false);
    }
    setConfigLocal(cfg, currentSkin);
    if (immediate) {
      if (saveTimer !== null) { window.clearTimeout(saveTimer); saveTimer = null; }
      persistConfigNow(cfg);
    } else {
      scheduleSave();
    }
  }

  function syncFieldValues(): void {
    const cfg = getWoundState().config;
    const sp = activeSpecies();
    const sec = sp ? cfg?.byCharacter?.[sp] : undefined;
    speciesSel.value = sp;

    for (const field of COLOR_FIELDS) {
      const ui = colorInputs.get(field)!;
      const normalized = toPickerHex(sec?.[field] ?? cfg?.[field], DEFAULT_WOUND_COLORS[field]).toUpperCase();
      ui.picker.value = normalized.toLowerCase();
      if (document.activeElement !== ui.hex) ui.hex.value = normalized;
    }
    tintCb.checked = typeof sec?.coloredMuscleDamageTint === "boolean"
      ? sec.coloredMuscleDamageTint : (cfg?.coloredMuscleDamageTint ?? true);

    const enVal = sp ? (sec?.speciesLabel ?? "") : (cfg?.speciesLabel ?? "");
    const zhVal = sp ? readLocaleZh(sec?.locales) : readLocaleZh(cfg?.locales);
    if (document.activeElement !== enInput) enInput.value = enVal;
    if (document.activeElement !== zhInput) zhInput.value = zhVal;
  }

  function syncTexts(): void {
    titleText.textContent = t("woundView.config.title");
    speciesLbl.textContent = t("woundView.config.speciesLabel");
    speciesSel.options[0].textContent = t("woundView.config.speciesCommon");
    autoGenTitle.textContent = t("woundView.config.autoGenSection");
    genBtn.textContent = t("woundView.config.genSilhouetteBtn");
    matchBtn.textContent = t("woundView.config.matchColorsBtn");
    resetBtn.textContent = t("woundView.config.resetExpBtn");
    colorsTitle.textContent = t("woundView.config.colorsSection");
    for (const f of COLOR_FIELDS) colorInputs.get(f)!.label.textContent = t(`woundView.config.${f}`);
    presetsLbl.textContent = t("woundView.config.presetsLabel");
    for (const p of COLOR_PRESETS) {
      const btn = root.querySelector<HTMLButtonElement>(`[data-preset="${p.id}"]`)!;
      (btn.lastElementChild as HTMLElement).textContent = t(`woundView.preset.${p.id}`);
    }
    displayTitle.textContent = t("woundView.config.displaySection");
    tintTxt.textContent = t("woundView.config.coloredDamageTint");
    enLbl.textContent = t("woundView.config.speciesTitleEn");
    zhLbl.textContent = t("woundView.config.speciesTitleZh");
    const ph = t("woundView.config.speciesTitlePlaceholder");
    enInput.placeholder = ph;
    zhInput.placeholder = ph;
    renderStatus();
  }

  function setBusy(busy: boolean): void {
    actionBusy = busy;
    const dis = actionBusy || !currentSkin;
    genBtn.disabled = dis; matchBtn.disabled = dis; resetBtn.disabled = dis;
  }

  speciesSel.addEventListener("change", () => {
    const nextSpecies = speciesSel.value;
    const prevSpecies = activeSpecies();
    if (nextSpecies === prevSpecies) return;
    speciesSel.value = prevSpecies;
    guardUnsavedCurrentPart(skinRoot, () => sessionStore.setState({ woundSpecies: nextSpecies }));
  });

  for (const field of COLOR_FIELDS) {
    const ui = colorInputs.get(field)!;
    const applyPicker = (): void => {
      const hex = ui.picker.value.toUpperCase();
      ui.hex.value = hex;
      mutateActiveScope((target) => { target[field] = hex; });
    };
    ui.picker.addEventListener("input", applyPicker);
    ui.picker.addEventListener("change", applyPicker);
    ui.hex.addEventListener("input", () => {
      const val = ui.hex.value.trim();
      if (!isValidHexColor(val)) return;
      const upper = val.toUpperCase();
      ui.picker.value = toPickerHex(upper, DEFAULT_WOUND_COLORS[field]).toLowerCase();
      mutateActiveScope((target) => { target[field] = upper; });
    });
  }

  for (const p of COLOR_PRESETS) {
    root.querySelector<HTMLButtonElement>(`[data-preset="${p.id}"]`)!.addEventListener("click", () => {
      mutateActiveScope((target) => {
        target.panelColor = p.panelColor; target.panelAccentColor = p.panelAccentColor;
        target.panelTextColor = p.panelTextColor; target.panelCritTextColor = p.panelCritTextColor;
      });
    });
  }

  tintCb.addEventListener("change", () => {
    const checked = tintCb.checked;
    mutateActiveScope((target, cfg, isRoot) => { if (isRoot) cfg.coloredMuscleDamageTint = checked; else target.coloredMuscleDamageTint = checked; });
  });
  enInput.addEventListener("input", () => mutateActiveScope((target) => { target.speciesLabel = enInput.value.trim() || undefined; }));
  zhInput.addEventListener("input", () => {
    const val = zhInput.value.trim();
    mutateActiveScope((target) => {
      const locs = { ...(target.locales ?? {}) };
      if (val) locs["zh-CN"] = { speciesLabel: val };
      else delete locs["zh-CN"];
      target.locales = Object.keys(locs).length > 0 ? locs : undefined;
    });
  });

  genBtn.addEventListener("click", () => {
    if (!currentSkin || actionBusy) return;
    setBusy(true);
    const skin = currentSkin, sp = activeSpecies() || null;
    void generateWoundViewAssets(skinRoot, skin, sp, true, false)
      .then(async (res) => {
        await loadComposite(skinRoot, { skinName: skin, species: sp ?? "" });
        bumpPartListVersion(); bumpWoundViewVersion();
        showToast(fmtWoundText("woundView.config.genSilhouetteDone", { count: res.writtenFiles.length }), "info");
        if (res.warnings.length > 0) showToast(res.warnings[0], "warn");
      })
      .catch((err: ApiError) => showToast(err?.message ?? String(err), "error"))
      .finally(() => setBusy(false));
  });

  matchBtn.addEventListener("click", () => {
    if (!currentSkin || actionBusy) return;
    setBusy(true);
    const skin = currentSkin, sp = activeSpecies() || null;
    void suggestWoundPanelColors(skinRoot, skin, sp)
      .then((res) => {
        if (!res.hasValidPalette) { showToast(t("woundView.config.matchColorsEmpty"), "warn"); return; }
        mutateActiveScope((target) => {
          target.panelColor = res.panelColor; target.panelAccentColor = res.panelAccentColor;
          target.panelTextColor = res.panelTextColor; target.panelCritTextColor = res.panelCritTextColor;
        }, true);
        showToast(t("woundView.config.matchColorsDone"), "info");
      })
      .catch((err: ApiError) => showToast(err?.message ?? String(err), "error"))
      .finally(() => setBusy(false));
  });

  resetBtn.addEventListener("click", () => {
    if (!currentSkin || actionBusy) return;
    const skin = currentSkin, sp = activeSpecies() || null;
    openResetConfirmModal(() => {
      setBusy(true);
      void resetWoundViewToExp(skinRoot, skin, sp)
        .then(async (res) => {
          await loadComposite(skinRoot, { skinName: skin, species: sp ?? "" });
          bumpPartListVersion(); bumpWoundViewVersion();
          showToast(fmtWoundText("woundView.config.resetDone", { count: res.writtenFiles.length }), "info");
        })
        .catch((err: ApiError) => showToast(err?.message ?? String(err), "error"))
        .finally(() => setBusy(false));
    });
  });

  function syncSession(): void {
    const sess = sessionStore.getState();
    const visible = isWoundViewSelection(sess);
    root.style.display = visible ? "flex" : "none";
    if (sess.currentSkinName !== currentSkin) {
      flushPendingSave();
      currentSkin = sess.currentSkinName;
      saveStatus = "idle";
      renderStatus();
      if (currentSkin && visible) void loadWoundConfigIntoCache(skinRoot, currentSkin);
    } else if (visible && currentSkin && getWoundState().configSkinName !== currentSkin) {
      void loadWoundConfigIntoCache(skinRoot, currentSkin);
    }
    setBusy(actionBusy);
    if (visible) syncFieldValues();
  }

  syncTexts();
  syncSession();

  const unsubWound = subscribeWoundState(() => { if (isWoundViewSelection(sessionStore.getState())) syncFieldValues(); });
  const unsubSession = sessionStore.subscribe(syncSession);
  const unsubLang = subscribeLang(syncTexts);

  return () => {
    flushPendingSave();
    if (statusTimer !== null) window.clearTimeout(statusTimer);
    unsubWound(); unsubSession(); unsubLang();
    root.remove();
  };
}
