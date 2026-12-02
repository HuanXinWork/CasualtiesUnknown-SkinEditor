// 右侧主界面立绘与选角配置面板：物种切换、6 姿态一键生成、开关与偏移/文案实时双向同步。

import { generateMenuPortraits } from "../apiClient/autoGen";
import type { MenuLocaleText, MenuPortraitSection } from "../apiClient/menu";
import { currentLang, subscribeLang, t } from "../i18n";
import { bumpMenuPreviewVersion, bumpPartListVersion } from "../stateStore";
import { showToast } from "../toast";
import {
  clampMenuOffset,
  clampMenuScale,
  getMenuStateSnapshot,
  MENU_OFFSET_MAX,
  MENU_OFFSET_MIN,
  MENU_SCALE_MAX,
  MENU_SCALE_MIN,
  MENU_SPECIES_OPTIONS,
  readMenuLocaleText,
  resolveEffectiveMenuSettings,
  retainMenuSharedState,
  setMenuPointFilter,
  setMenuSpecies,
  updateMenuConfigFields,
  updateMenuLocaleText,
} from "./sharedState";

const STYLE_ID = "menu-panel-styles";

type BooleanFlagKey =
  | "hideOriginalOutline"
  | "hideOriginalShine"
  | "hideOriginalSelectFrame"
  | "preserveAspect"
  | "selectPreserveAspect";

type NumericFieldKey =
  | "portraitOffsetX"
  | "portraitOffsetY"
  | "portraitScale"
  | "selectOffsetX"
  | "selectOffsetY"
  | "selectScale"
  | "titleOffsetX"
  | "titleOffsetY";

const NUMERIC_GROUPS: Array<{ titleKey: string; fields: Array<[NumericFieldKey, string, boolean]> }> = [
  {
    titleKey: "menuPanel.groupPortrait",
    fields: [
      ["portraitOffsetX", "menuPanel.axisX", false],
      ["portraitOffsetY", "menuPanel.axisY", false],
      ["portraitScale", "menuPanel.scale", true],
    ],
  },
  {
    titleKey: "menuPanel.groupSelect",
    fields: [
      ["selectOffsetX", "menuPanel.axisX", false],
      ["selectOffsetY", "menuPanel.axisY", false],
      ["selectScale", "menuPanel.scale", true],
    ],
  },
  {
    titleKey: "menuPanel.groupTitle",
    fields: [
      ["titleOffsetX", "menuPanel.axisX", false],
      ["titleOffsetY", "menuPanel.axisY", false],
    ],
  },
];

function ensureMenuStyles(): void {
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement("style");
  style.id = STYLE_ID;
  style.textContent =
    `.mp-root{padding:8px 10px;display:flex;flex-direction:column;gap:8px;font-size:12px;height:100%;overflow:auto;box-sizing:border-box}` +
    `.mp-header{display:flex;align-items:center;justify-content:space-between;gap:6px}` +
    `.mp-title{margin:0;font-size:13px;font-weight:600}.mp-status{font-size:11px;min-height:14px}` +
    `.mp-sec{border-top:1px solid rgba(var(--border-rgb),var(--border-opacity));padding-top:7px;display:flex;flex-direction:column;gap:6px}` +
    `.mp-sec-title{margin:0;font-size:11px;font-weight:600;opacity:.78}` +
    `.mp-row{display:flex;align-items:center;justify-content:space-between;gap:6px}` +
    `.mp-row>label{flex:0 0 auto;font-size:11px;opacity:.85}.mp-row>select{flex:1;min-width:0;font-size:11px;padding:3px 6px}` +
    `.mp-check{display:flex;align-items:center;gap:6px;font-size:11px;cursor:pointer;user-select:none}` +
    `.mp-grid3{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:4px;align-items:end}` +
    `.mp-num-cell{display:flex;flex-direction:column;gap:2px;min-width:0}` +
    `.mp-num-cell span{font-size:10px;opacity:.72}.mp-num-cell input{width:100%;min-width:0;box-sizing:border-box;padding:3px 4px;font-size:11px}` +
    `.mp-tabs{display:flex;gap:4px}.mp-tabs .btn{flex:1;padding:3px 6px;font-size:11px}` +
    `.mp-field{display:flex;flex-direction:column;gap:3px}.mp-field span{font-size:11px;opacity:.82}` +
    `.mp-field textarea{resize:vertical;min-height:46px;font-size:11px;line-height:1.35;box-sizing:border-box;width:100%}` +
    `.mp-field input{box-sizing:border-box;width:100%;font-size:11px}`;
  document.head.appendChild(style);
}

export function mountMenuConfigPanel(container: HTMLElement, skinRoot: string): () => void {
  ensureMenuStyles();
  container.classList.add("panel");
  container.innerHTML = "";

  const root = document.createElement("div");
  root.className = "mp-root";
  container.appendChild(root);

  let poseSpecies: (typeof MENU_SPECIES_OPTIONS)[number] = "Experiment";
  let hiRes2x = false;
  let textLocale: "zh-CN" | "en" = currentLang() === "zh" ? "zh-CN" : "en";
  let generating = false;
  let renderedHasSkin: boolean | null = null;

  interface FormRefs {
    statusEl: HTMLElement;
    speciesSel: HTMLSelectElement;
    poseRow: HTMLElement;
    poseSel: HTMLSelectElement;
    hiResCb: HTMLInputElement;
    genMenuBtn: HTMLButtonElement;
    genSelectBtn: HTMLButtonElement;
    boolInputs: Map<BooleanFlagKey, HTMLInputElement>;
    pointFilterSel: HTMLSelectElement;
    numInputs: Map<NumericFieldKey, HTMLInputElement>;
    localeZhBtn: HTMLButtonElement;
    localeEnBtn: HTMLButtonElement;
    selectNameInput: HTMLInputElement;
    selectDescInput: HTMLTextAreaElement;
    selectQuirksInput: HTMLTextAreaElement;
  }
  let refs: FormRefs | null = null;

  function renderStatus(): void {
    if (!refs) return;
    const st = getMenuStateSnapshot().saveStatus;
    const el = refs.statusEl;
    const statusMap = {
      saving: { text: t("menuPanel.saving"), color: "var(--on-background)", opacity: "0.75" },
      saved: { text: t("menuPanel.saved"), color: "var(--ok-color)", opacity: "1" },
      failed: { text: t("menuPanel.saveFailed"), color: "var(--danger-color)", opacity: "1" },
      idle: { text: "", color: "", opacity: "0" },
    }[st];
    el.textContent = statusMap.text;
    el.style.color = statusMap.color;
    el.style.opacity = statusMap.opacity;
  }

  function syncFormValues(onlyOffsets = false): void {
    if (!refs) return;
    const snap = getMenuStateSnapshot();
    const resolved = resolveEffectiveMenuSettings(snap.config, snap.species, currentLang());

    for (const grp of NUMERIC_GROUPS) {
      for (const [key, , isScale] of grp.fields) {
        const inp = refs.numInputs.get(key);
        if (!inp || document.activeElement === inp) continue;
        const val = resolved[key];
        inp.value = isScale ? Number(val.toFixed(3)).toString() : String(Math.round(val * 10) / 10);
      }
    }
    if (onlyOffsets) return;

    refs.speciesSel.value = snap.species;
    refs.poseRow.style.display = snap.species === "" ? "flex" : "none";
    refs.poseSel.value = poseSpecies;
    refs.hiResCb.checked = hiRes2x;
    refs.genMenuBtn.disabled = generating;
    refs.genSelectBtn.disabled = generating;
    refs.genMenuBtn.textContent = generating ? t("menuPanel.generating") : t("menuPanel.genMenuBtn");
    refs.genSelectBtn.textContent = generating ? t("menuPanel.generating") : t("menuPanel.genSelectBtn");

    for (const [key, cb] of refs.boolInputs) cb.checked = resolved[key];
    const sec = snap.species ? snap.config.byCharacter?.[snap.species] : undefined;
    const rawPt = snap.species ? sec?.pointFilter : snap.config.pointFilter;
    refs.pointFilterSel.value = rawPt === true ? "point" : rawPt === false ? "bilinear" : "auto";
    refs.localeZhBtn.classList.toggle("btn-primary", textLocale === "zh-CN");
    refs.localeEnBtn.classList.toggle("btn-primary", textLocale === "en");

    const { values, placeholders } = readMenuLocaleText(textLocale);
    syncTextControl(refs.selectNameInput, values.selectName ?? "", placeholders.selectName || t("menuPanel.selectNamePlaceholder"));
    syncTextControl(refs.selectDescInput, values.selectDesc ?? "", placeholders.selectDesc || t("menuPanel.selectDescPlaceholder"));
    syncTextControl(refs.selectQuirksInput, values.selectQuirks ?? "", placeholders.selectQuirks || t("menuPanel.selectQuirksPlaceholder"));
    renderStatus();
  }

  function buildUI(): void {
    const hasSkin = getMenuStateSnapshot().skinName !== null;
    renderedHasSkin = hasSkin;
    root.innerHTML = "";
    refs = null;

    const header = document.createElement("div");
    header.className = "mp-header";
    header.style.justifyContent = "flex-end";
    const statusEl = document.createElement("span");
    statusEl.className = "mp-status";
    header.append(statusEl);
    root.appendChild(header);

    if (!hasSkin) {
      const empty = document.createElement("div");
      empty.style.cssText = "opacity:0.7;font-size:11px;";
      empty.textContent = t("menuPanel.noSkin");
      root.appendChild(empty);
      return;
    }

    const speciesSec = makeSection();
    const speciesSel = makeSelect([["", t("menuPanel.speciesCommon")], ...MENU_SPECIES_OPTIONS.map((sp) => [sp, sp] as [string, string])], () => setMenuSpecies(speciesSel.value));
    const poseSel = makeSelect(MENU_SPECIES_OPTIONS.map((sp) => [sp, sp]), () => {
      poseSpecies = (poseSel.value as (typeof MENU_SPECIES_OPTIONS)[number]) || "Experiment";
    });
    const poseRow = makeLabeledRow(t("menuPanel.poseRefLabel"), poseSel);
    speciesSec.append(makeLabeledRow(t("menuPanel.speciesLabel"), speciesSel), poseRow);
    root.appendChild(speciesSec);

    const genSec = makeSection(t("menuPanel.sectionAutoGen"));
    const { wrap: hiResLabel, cb: hiResCb } = makeCheckbox(t("menuPanel.hiRes2x"), () => {
      hiRes2x = hiResCb.checked;
    });
    const genMenuBtn = makeGenBtn("btn btn-primary", () => void runAutoGen(true, false));
    const genSelectBtn = makeGenBtn("btn", () => void runAutoGen(false, true));
    genSec.append(hiResLabel, genMenuBtn, genSelectBtn);
    root.appendChild(genSec);

    const flagsSec = makeSection(t("menuPanel.sectionFlags"));
    const boolInputs = new Map<BooleanFlagKey, HTMLInputElement>();
    const flagSpecs: Array<[BooleanFlagKey, string]> = [
      ["hideOriginalOutline", "menuPanel.hideOriginalOutline"],
      ["hideOriginalShine", "menuPanel.hideOriginalShine"],
      ["hideOriginalSelectFrame", "menuPanel.hideOriginalSelectFrame"],
      ["preserveAspect", "menuPanel.preserveAspect"],
      ["selectPreserveAspect", "menuPanel.selectPreserveAspect"],
    ];
    for (const [key, i18nKey] of flagSpecs) {
      const { wrap, cb } = makeCheckbox(t(i18nKey), () => updateMenuConfigFields({ [key]: cb.checked } as Partial<MenuPortraitSection>));
      boolInputs.set(key, cb);
      flagsSec.appendChild(wrap);
    }
    const pointFilterSel = makeSelect(
      [["auto", t("menuPanel.pointFilterAuto")], ["point", t("menuPanel.pointFilterPoint")], ["bilinear", t("menuPanel.pointFilterBilinear")]],
      () => setMenuPointFilter(pointFilterSel.value as "auto" | "point" | "bilinear"),
    );
    flagsSec.appendChild(makeLabeledRow(t("menuPanel.pointFilterLabel"), pointFilterSel));
    root.appendChild(flagsSec);

    const transformSec = makeSection(t("menuPanel.sectionTransform"));
    const numInputs = new Map<NumericFieldKey, HTMLInputElement>();
    const resetBtn = document.createElement("button");
    resetBtn.type = "button";
    resetBtn.className = "btn";
    resetBtn.style.cssText = "padding:3px 4px;font-size:10px;white-space:nowrap;";
    resetBtn.textContent = t("menuPanel.resetOffsets");
    resetBtn.addEventListener("click", () => {
      updateMenuConfigFields({
        portraitOffsetX: 0, portraitOffsetY: 0, portraitScale: 1,
        selectOffsetX: 0, selectOffsetY: 0, selectScale: 1,
        titleOffsetX: 0, titleOffsetY: 0,
      });
    });

    for (const grp of NUMERIC_GROUPS) {
      const lbl = document.createElement("div");
      lbl.style.cssText = "font-size:11px;opacity:0.85;margin-top:2px;";
      lbl.textContent = t(grp.titleKey);
      const grid = document.createElement("div");
      grid.className = "mp-grid3";
      for (const [key, labelKey, isScale] of grp.fields) {
        const cell = document.createElement("label");
        cell.className = "mp-num-cell";
        const span = document.createElement("span");
        span.textContent = t(labelKey);
        const inp = document.createElement("input");
        inp.type = "number";
        inp.className = "input mono";
        inp.min = String(isScale ? MENU_SCALE_MIN : MENU_OFFSET_MIN);
        inp.max = String(isScale ? MENU_SCALE_MAX : MENU_OFFSET_MAX);
        inp.step = isScale ? "0.05" : "1";
        inp.addEventListener("input", () => {
          const raw = Number(inp.value);
          if (Number.isFinite(raw)) {
            updateMenuConfigFields({ [key]: isScale ? clampMenuScale(raw) : clampMenuOffset(raw) } as Partial<MenuPortraitSection>, { reason: "offsets" });
          }
        });
        inp.addEventListener("blur", () => syncFormValues(true));
        cell.append(span, inp);
        numInputs.set(key, inp);
        grid.appendChild(cell);
      }
      if (grp.titleKey === "menuPanel.groupTitle") grid.appendChild(resetBtn);
      transformSec.append(lbl, grid);
    }
    root.appendChild(transformSec);

    const textSec = makeSection(t("menuPanel.sectionSelectText"));
    const localeTabs = document.createElement("div");
    localeTabs.className = "mp-tabs";
    const localeZhBtn = makeLocaleBtn(t("menuPanel.localeZh"), () => {
      textLocale = "zh-CN";
      syncFormValues();
    });
    const localeEnBtn = makeLocaleBtn(t("menuPanel.localeEn"), () => {
      textLocale = "en";
      syncFormValues();
    });
    localeTabs.append(localeZhBtn, localeEnBtn);

    const bindTextField = (field: keyof MenuLocaleText, labelKey: string, multiline: boolean) => {
      const wrap = document.createElement("label");
      wrap.className = "mp-field";
      const span = document.createElement("span");
      span.textContent = t(labelKey);
      const el = multiline ? document.createElement("textarea") : document.createElement("input");
      el.className = "input";
      if (multiline) (el as HTMLTextAreaElement).rows = 3;
      else (el as HTMLInputElement).type = "text";
      el.addEventListener("input", () => updateMenuLocaleText(textLocale, field, el.value));
      wrap.append(span, el);
      return { wrap, el };
    };
    const fName = bindTextField("selectName", "menuPanel.selectNameLabel", false);
    const fDesc = bindTextField("selectDesc", "menuPanel.selectDescLabel", true);
    const fQuirks = bindTextField("selectQuirks", "menuPanel.selectQuirksLabel", true);
    textSec.append(localeTabs, fName.wrap, fDesc.wrap, fQuirks.wrap);
    root.appendChild(textSec);

    refs = {
      statusEl, speciesSel, poseRow, poseSel, hiResCb, genMenuBtn, genSelectBtn, boolInputs, pointFilterSel,
      numInputs, localeZhBtn, localeEnBtn,
      selectNameInput: fName.el as HTMLInputElement,
      selectDescInput: fDesc.el as HTMLTextAreaElement,
      selectQuirksInput: fQuirks.el as HTMLTextAreaElement,
    };
    syncFormValues();
  }

  async function runAutoGen(includeMenu: boolean, includeSelect: boolean): Promise<void> {
    const snap = getMenuStateSnapshot();
    if (!snap.skinName || generating) return;
    generating = true;
    syncFormValues();
    try {
      const res = await generateMenuPortraits({
        skinRoot,
        skinName: snap.skinName,
        species: snap.species || null,
        poseSpecies: snap.species ? null : poseSpecies,
        includeMenu,
        includeSelect,
        hiRes2x: includeMenu ? hiRes2x : false,
        overwriteExisting: true,
      });
      bumpPartListVersion();
      bumpMenuPreviewVersion();
      if (res.warnings.length > 0) showToast(`${t("menuPanel.genWarningPrefix")}${res.warnings[0]}`, "warn");
      else showToast(t("menuPanel.genSuccess").replace("{n}", String(res.writtenFiles.length)), "info");
    } catch (e) {
      console.warn("[menuPanel] generateMenuPortraits failed", e);
      showToast((e as { message?: string })?.message ?? String(e), "error");
    } finally {
      generating = false;
      syncFormValues();
    }
  }

  const unsubShared = retainMenuSharedState(skinRoot, (reason) => {
    const hasSkin = getMenuStateSnapshot().skinName !== null;
    if (renderedHasSkin !== hasSkin) buildUI();
    else if (reason === "status") renderStatus();
    else if (reason === "offsets") syncFormValues(true);
    else if (reason === "config" || reason === "species" || reason === "all") syncFormValues(false);
  });
  const unsubLang = subscribeLang(buildUI);
  buildUI();

  return () => {
    unsubShared();
    unsubLang();
  };
}

function makeSection(titleText?: string): HTMLElement {
  const sec = document.createElement("section");
  sec.className = "mp-sec";
  if (titleText) {
    const h = document.createElement("h4");
    h.className = "mp-sec-title";
    h.textContent = titleText;
    sec.appendChild(h);
  }
  return sec;
}

function makeSelect(options: Array<[string, string]>, onChange: () => void): HTMLSelectElement {
  const sel = document.createElement("select");
  sel.className = "input";
  for (const [val, label] of options) sel.add(new Option(label, val));
  sel.addEventListener("change", onChange);
  return sel;
}

function makeLabeledRow(labelText: string, control: HTMLElement): HTMLElement {
  const row = document.createElement("div");
  row.className = "mp-row";
  const label = document.createElement("label");
  label.textContent = labelText;
  row.append(label, control);
  return row;
}

function makeCheckbox(labelText: string, onChange: () => void) {
  const wrap = document.createElement("label");
  wrap.className = "mp-check";
  const cb = document.createElement("input");
  cb.type = "checkbox";
  cb.addEventListener("change", onChange);
  const span = document.createElement("span");
  span.textContent = labelText;
  wrap.append(cb, span);
  return { wrap, cb };
}

function makeGenBtn(cls: string, onClick: () => void): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = cls;
  btn.style.cssText = "font-size:11px;padding:5px 8px;width:100%;";
  btn.addEventListener("click", onClick);
  return btn;
}

function makeLocaleBtn(label: string, onClick: () => void): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "btn";
  btn.textContent = label;
  btn.addEventListener("click", onClick);
  return btn;
}

function syncTextControl(el: HTMLInputElement | HTMLTextAreaElement, value: string, placeholder: string): void {
  el.placeholder = placeholder;
  if (document.activeElement !== el && el.value !== value) el.value = value;
}
