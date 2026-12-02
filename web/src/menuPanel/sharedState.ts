// 主界面立绘与选角档案共享状态：缓存 Menu/menu.json、7 槽位降采样预览图并协调拖拽微调与去抖落盘。

import {
  loadMenuPortraitConfig,
  loadMenuSlotPreview,
  saveMenuPortraitConfig,
  type MenuLocaleText,
  type MenuPortraitConfig,
  type MenuPortraitSection,
  type MenuTextureSlot,
} from "../apiClient/menu";
import { decodeRgbaB64 } from "../apiClient/wound";
import { t } from "../i18n";
import { parsePartId, sessionStore, type Lang } from "../stateStore";
import { showToast } from "../toast";

export type MenuPreviewTab = "portrait" | "select";
export type MenuSaveStatus = "idle" | "saving" | "saved" | "failed";
export type MenuChangeReason = "all" | "config" | "slots" | "tab" | "status" | "offsets" | "species";

export interface MenuSlotPreview {
  slot: MenuTextureSlot;
  canvas: HTMLCanvasElement;
  width: number;
  height: number;
  origWidth: number;
  origHeight: number;
  relPath: string | null;
}

export type ResolvedMenuSettings = Omit<MenuPortraitConfig, "version" | "locales" | "byCharacter"> & {
  selectName: string;
  selectDesc: string;
  selectQuirks: string;
};

export interface MenuStateSnapshot {
  skinName: string | null;
  species: string;
  config: MenuPortraitConfig;
  slots: Partial<Record<MenuTextureSlot, MenuSlotPreview | null>>;
  activeTab: MenuPreviewTab;
  saveStatus: MenuSaveStatus;
}

export const MENU_SPECIES_OPTIONS = ["Experiment", "Milky", "Dune"] as const;
export const MENU_OFFSET_MIN = -4000;
export const MENU_OFFSET_MAX = 4000;
export const MENU_SCALE_MIN = 0.1;
export const MENU_SCALE_MAX = 5.0;

const ALL_SLOTS: readonly MenuTextureSlot[] = ["portrait", "blink1", "blink2", "outline", "shine", "selectInner", "selectFrame"];
const OFFSET_KEYS = ["portraitOffsetX", "portraitOffsetY", "selectOffsetX", "selectOffsetY", "titleOffsetX", "titleOffsetY"] as const;
const SCALE_KEYS = ["portraitScale", "selectScale"] as const;
const OVERRIDE_KEYS = [
  "preserveAspect",
  "selectPreserveAspect",
  "pointFilter",
  "hideOriginalOutline",
  "hideOriginalShine",
  "hideOriginalSelectFrame",
  ...OFFSET_KEYS,
  ...SCALE_KEYS,
] as const;

const DEFAULT_CONFIG: MenuPortraitConfig = {
  version: 1,
  preserveAspect: true,
  selectPreserveAspect: true,
  pointFilter: undefined,
  hideOriginalOutline: true,
  hideOriginalShine: true,
  hideOriginalSelectFrame: true,
  portraitOffsetX: 0,
  portraitOffsetY: 0,
  portraitScale: 1,
  selectOffsetX: 0,
  selectOffsetY: 0,
  selectScale: 1,
  titleOffsetX: 0,
  titleOffsetY: 0,
};

type MenuListener = (reason: MenuChangeReason) => void;

export const createDefaultMenuConfig = (): MenuPortraitConfig => ({ ...DEFAULT_CONFIG });
export const normalizeMenuSpecies = (raw: string | null | undefined): string =>
  (MENU_SPECIES_OPTIONS as readonly string[]).includes(raw?.trim() ?? "") ? raw!.trim() : "";
export const clampMenuOffset = (v: number): number =>
  Number.isFinite(v) ? Math.max(MENU_OFFSET_MIN, Math.min(MENU_OFFSET_MAX, v)) : 0;
export const clampMenuScale = (v: number): number =>
  Number.isFinite(v) ? Math.max(MENU_SCALE_MIN, Math.min(MENU_SCALE_MAX, v)) : 1;

function findLocaleEntry(locales: Record<string, MenuLocaleText> | undefined, want: string) {
  if (!locales) return null;
  const lower = want.toLowerCase();
  for (const [key, entry] of Object.entries(locales)) {
    if (key.toLowerCase() === lower && entry) return { key, entry };
  }
  return null;
}

function applyLocaleFields(dst: ResolvedMenuSettings, loc: MenuLocaleText | undefined): void {
  if (!loc) return;
  if (loc.selectName) dst.selectName = loc.selectName;
  if (loc.selectDesc) dst.selectDesc = loc.selectDesc;
  if (loc.selectQuirks) dst.selectQuirks = loc.selectQuirks;
}

/** 按「byCharacter[species] > locales[lang] > 顶层」优先级解析当前生效设置。 */
export function resolveEffectiveMenuSettings(cfg: MenuPortraitConfig, species: string, lang: Lang): ResolvedMenuSettings {
  const localeTag = lang === "zh" ? "zh-CN" : null;
  const out: ResolvedMenuSettings = {
    ...cfg,
    selectName: cfg.selectName ?? "",
    selectDesc: cfg.selectDesc ?? "",
    selectQuirks: cfg.selectQuirks ?? "",
  };
  if (localeTag) applyLocaleFields(out, findLocaleEntry(cfg.locales, localeTag)?.entry);

  const normSp = normalizeMenuSpecies(species);
  const sec = normSp ? cfg.byCharacter?.[normSp] : undefined;
  if (!sec) return out;
  for (const key of OVERRIDE_KEYS) {
    if (sec[key] !== undefined) (out as unknown as Record<string, unknown>)[key] = sec[key];
  }
  if (sec.selectName) out.selectName = sec.selectName;
  if (sec.selectDesc) out.selectDesc = sec.selectDesc;
  if (sec.selectQuirks) out.selectQuirks = sec.selectQuirks;
  if (localeTag) applyLocaleFields(out, findLocaleEntry(sec.locales, localeTag)?.entry);
  return out;
}

class MenuSharedController {
  private skinRoot = "";
  private consumers = new Set<MenuListener>();
  private unsubSession: (() => void) | null = null;
  private saveTimer: number | null = null;
  private statusTimer: number | null = null;
  private saveSeq = 0;
  private configSeq = 0;
  private slotSeq = 0;
  private prevKey = { skinName: null as string | null, species: "", cat: null as string | null, part: null as string | null, previewVer: -1, layerVer: -1 };
  private state: MenuStateSnapshot = {
    skinName: null,
    species: "",
    config: createDefaultMenuConfig(),
    slots: {},
    activeTab: "portrait",
    saveStatus: "idle",
  };

  attach(skinRoot: string, listener: MenuListener): () => void {
    if (this.skinRoot !== skinRoot) {
      this.flushPendingSave();
      this.skinRoot = skinRoot;
    }
    this.consumers.add(listener);
    if (!this.unsubSession) this.bindSession();
    return () => {
      this.consumers.delete(listener);
      if (this.consumers.size === 0) this.teardown();
    };
  }

  getSnapshot = (): MenuStateSnapshot => this.state;

  setActiveTab(tab: MenuPreviewTab): void {
    if (this.state.activeTab === tab) return;
    this.state.activeTab = tab;
    this.emit("tab");
  }

  setSpecies(species: string): void {
    const next = normalizeMenuSpecies(species);
    if (sessionStore.getState().menuSpecies !== next) {
      sessionStore.setState({ menuSpecies: next });
      return;
    }
    if (this.state.species !== next) {
      this.state.species = next;
      this.emit("species");
      void this.reloadSlots();
    }
  }

  updateConfigFields(patch: Partial<MenuPortraitSection>, options?: { deferSave?: boolean; reason?: MenuChangeReason }): void {
    if (!this.state.skinName) return;
    const clamped: Partial<MenuPortraitSection> = { ...patch };
    for (const key of OFFSET_KEYS) if (clamped[key] !== undefined) clamped[key] = clampMenuOffset(clamped[key]!);
    for (const key of SCALE_KEYS) if (clamped[key] !== undefined) clamped[key] = clampMenuScale(clamped[key]!);
    Object.assign(this.getOrCreateTargetSection(), clamped);
    this.emit(options?.reason ?? "config");
    if (!options?.deferSave) this.scheduleSave();
  }

  setPointFilter(mode: "auto" | "point" | "bilinear"): void {
    if (!this.state.skinName) return;
    const target = this.getOrCreateTargetSection();
    if (mode === "auto") delete target.pointFilter;
    else target.pointFilter = mode === "point";
    this.emit("config");
    this.scheduleSave();
  }

  updateLocaleText(localeMode: "en" | "zh-CN", field: keyof MenuLocaleText, value: string): void {
    if (!this.state.skinName) return;
    const target = this.getOrCreateTargetSection();
    if (localeMode === "en") {
      if (value) target[field] = value;
      else delete target[field];
    } else {
      const locales = (target.locales ??= {});
      const key = findLocaleEntry(locales, "zh-CN")?.key ?? "zh-CN";
      const loc = (locales[key] ??= {});
      if (value) loc[field] = value;
      else delete loc[field];
      if (!loc.selectName && !loc.selectDesc && !loc.selectQuirks) delete locales[key];
      if (Object.keys(locales).length === 0) delete target.locales;
    }
    this.emit("config");
    this.scheduleSave();
  }

  readLocaleText(localeMode: "en" | "zh-CN"): { values: MenuLocaleText; placeholders: MenuLocaleText } {
    const readFrom = (obj: MenuPortraitSection | MenuPortraitConfig | undefined): MenuLocaleText => {
      const src = localeMode === "en" ? obj : findLocaleEntry(obj?.locales, "zh-CN")?.entry;
      return { selectName: src?.selectName ?? "", selectDesc: src?.selectDesc ?? "", selectQuirks: src?.selectQuirks ?? "" };
    };
    const rootVals = readFrom(this.state.config);
    return this.state.species
      ? { values: readFrom(this.state.config.byCharacter?.[this.state.species]), placeholders: rootVals }
      : { values: rootVals, placeholders: {} };
  }

  commitPendingSave = (): void => this.scheduleSave(true);

  flushPendingSave(): void {
    if (this.saveTimer === null) return;
    window.clearTimeout(this.saveTimer);
    this.saveTimer = null;
    if (!this.state.skinName || !this.skinRoot) return;
    void saveMenuPortraitConfig(this.skinRoot, this.state.skinName, structuredClone(this.state.config)).catch((e) =>
      console.warn("[menuPanel] flush saveMenuPortraitConfig failed", e),
    );
  }

  private getOrCreateTargetSection(): MenuPortraitSection | MenuPortraitConfig {
    if (!this.state.species) return this.state.config;
    const byChar = (this.state.config.byCharacter ??= {});
    return (byChar[this.state.species] ??= {});
  }

  private emit(reason: MenuChangeReason): void {
    for (const cb of this.consumers) cb(reason);
  }

  private setSaveStatus(next: MenuSaveStatus): void {
    this.state.saveStatus = next;
    if (this.statusTimer !== null) {
      window.clearTimeout(this.statusTimer);
      this.statusTimer = null;
    }
    if (next === "saved" || next === "failed") {
      this.statusTimer = window.setTimeout(() => {
        this.statusTimer = null;
        if (this.state.saveStatus === next) {
          this.state.saveStatus = "idle";
          this.emit("status");
        }
      }, 1600);
    }
    this.emit("status");
  }

  private scheduleSave(immediate = false): void {
    if (!this.state.skinName) return;
    if (this.saveTimer !== null) window.clearTimeout(this.saveTimer);
    const targetSkin = this.state.skinName;
    const doSave = (): void => {
      this.saveTimer = null;
      if (this.state.skinName !== targetSkin) return;
      const seq = ++this.saveSeq;
      this.setSaveStatus("saving");
      saveMenuPortraitConfig(this.skinRoot, targetSkin, structuredClone(this.state.config))
        .then((saved) => {
          if (this.state.skinName !== targetSkin) return;
          // 仅当期间无更新编辑入队时采用服务端返回，避免覆盖拖拽中的偏移值。
          if (seq === this.saveSeq && this.saveTimer === null) this.state.config = saved;
          this.setSaveStatus("saved");
        })
        .catch((e) => {
          console.warn("[menuPanel] saveMenuPortraitConfig failed", e);
          if (this.state.skinName === targetSkin) {
            this.setSaveStatus("failed");
            showToast(`${t("menuPanel.saveFailed")}: ${(e as { message?: string })?.message ?? String(e)}`, "error");
          }
        });
    };
    if (immediate) doSave();
    else this.saveTimer = window.setTimeout(doSave, 300);
  }

  private bindSession(): void {
    const sync = (): void => {
      const s = sessionStore.getState();
      const prev = this.prevKey;
      const nextSpecies = normalizeMenuSpecies(s.menuSpecies);
      const skinChanged = s.currentSkinName !== prev.skinName;
      const speciesChanged = nextSpecies !== prev.species;
      const previewChanged = s.menuPreviewVersion !== prev.previewVer;
      const layerChanged = s.layerSnapshotVersion !== prev.layerVer;
      const selChanged = s.selectedCategory !== prev.cat || s.selectedPartName !== prev.part;

      this.prevKey = {
        skinName: s.currentSkinName,
        species: nextSpecies,
        cat: s.selectedCategory,
        part: s.selectedPartName,
        previewVer: s.menuPreviewVersion,
        layerVer: s.layerSnapshotVersion,
      };

      if (selChanged && s.selectedCategory === "Menu" && s.selectedPartName) {
        const wantTab: MenuPreviewTab = s.selectedPartName.toLowerCase().includes("select") ? "select" : "portrait";
        if (this.state.activeTab !== wantTab) {
          this.state.activeTab = wantTab;
          this.emit("tab");
        }
      }
      if (skinChanged) {
        this.flushPendingSave();
        this.state.skinName = s.currentSkinName;
        this.state.species = nextSpecies;
        void this.reloadForSkin(s.currentSkinName);
        return;
      }
      if (speciesChanged) {
        this.state.species = nextSpecies;
        this.emit("species");
        void this.reloadSlots();
      } else if (
        previewChanged ||
        (layerChanged && (s.selectedCategory === "Menu" || (s.currentPartId ? parsePartId(s.currentPartId)?.category === "Menu" : false)))
      ) {
        void this.reloadSlots();
      }
    };
    sync();
    this.unsubSession = sessionStore.subscribe(sync);
  }

  private async reloadForSkin(skinName: string | null): Promise<void> {
    const seq = ++this.configSeq;
    this.state.saveStatus = "idle";
    if (!skinName) {
      this.state.config = createDefaultMenuConfig();
      this.state.slots = {};
      this.emit("all");
      return;
    }
    this.emit("all");
    const slotsPromise = this.reloadSlots();
    try {
      const cfg = await loadMenuPortraitConfig(this.skinRoot, skinName);
      if (seq === this.configSeq) this.state.config = cfg;
    } catch (e) {
      if (seq === this.configSeq) {
        console.warn("[menuPanel] loadMenuPortraitConfig failed", e);
        this.state.config = createDefaultMenuConfig();
        showToast(`${t("menuPanel.loadFailed")}: ${(e as { message?: string })?.message ?? String(e)}`, "error");
      }
    } finally {
      if (seq === this.configSeq) this.emit("config");
    }
    await slotsPromise;
  }

  async reloadSlots(): Promise<void> {
    const { skinName, species } = this.state;
    const seq = ++this.slotSeq;
    if (!skinName) {
      this.state.slots = {};
      this.emit("slots");
      return;
    }
    const results = await Promise.all(
      ALL_SLOTS.map(async (slot): Promise<[MenuTextureSlot, MenuSlotPreview | null]> => {
        try {
          const res = await loadMenuSlotPreview(this.skinRoot, skinName, species || null, slot, 480);
          if (!res.exists || res.width <= 0 || res.height <= 0 || !res.rgbaB64) return [slot, null];
          return [slot, { slot, canvas: decodeToCanvas(res.rgbaB64, res.width, res.height), width: res.width, height: res.height, origWidth: res.origWidth, origHeight: res.origHeight, relPath: res.relPath }];
        } catch (e) {
          console.warn(`[menuPanel] loadMenuSlotPreview(${slot}) failed`, e);
          return [slot, null];
        }
      }),
    );
    if (seq !== this.slotSeq || this.state.skinName !== skinName) return;
    const nextSlots: Partial<Record<MenuTextureSlot, MenuSlotPreview | null>> = {};
    for (const [slot, entry] of results) nextSlots[slot] = entry;
    this.state.slots = nextSlots;
    this.emit("slots");
  }

  private teardown(): void {
    this.flushPendingSave();
    if (this.statusTimer !== null) window.clearTimeout(this.statusTimer);
    this.statusTimer = null;
    this.unsubSession?.();
    this.unsubSession = null;
    this.prevKey = { skinName: null, species: "", cat: null, part: null, previewVer: -1, layerVer: -1 };
  }
}

function decodeToCanvas(rgbaB64: string, width: number, height: number): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;
  const bytes = decodeRgbaB64(rgbaB64);
  const imgData = ctx.createImageData(width, height);
  imgData.data.set(bytes.subarray(0, imgData.data.length));
  ctx.putImageData(imgData, 0, 0);
  return canvas;
}

const sharedController = new MenuSharedController();
export const retainMenuSharedState = (skinRoot: string, listener: MenuListener): (() => void) =>
  sharedController.attach(skinRoot, listener);
export const getMenuStateSnapshot = (): MenuStateSnapshot => sharedController.getSnapshot();
export const setMenuPreviewTab = (tab: MenuPreviewTab): void => sharedController.setActiveTab(tab);
export const setMenuSpecies = (species: string): void => sharedController.setSpecies(species);
export const updateMenuConfigFields = (patch: Partial<MenuPortraitSection>, options?: { deferSave?: boolean; reason?: MenuChangeReason }): void =>
  sharedController.updateConfigFields(patch, options);
export const setMenuPointFilter = (mode: "auto" | "point" | "bilinear"): void => sharedController.setPointFilter(mode);
export const updateMenuLocaleText = (localeMode: "en" | "zh-CN", field: keyof MenuLocaleText, value: string): void =>
  sharedController.updateLocaleText(localeMode, field, value);
export const readMenuLocaleText = (localeMode: "en" | "zh-CN") => sharedController.readLocaleText(localeMode);
export const commitMenuPendingSave = (): void => sharedController.commitPendingSave();
