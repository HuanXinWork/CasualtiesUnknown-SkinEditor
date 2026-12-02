// 主界面立绘与选角档案配置（`Menu/menu.json`）及贴图槽位探测/缩略图预览 API 客户端。

import { callApi } from "./index";

export interface MenuLocaleText {
  selectName?: string;
  selectDesc?: string;
  selectQuirks?: string;
}

export interface MenuPortraitSection {
  preserveAspect?: boolean;
  selectPreserveAspect?: boolean;
  pointFilter?: boolean;
  hideOriginalOutline?: boolean;
  hideOriginalShine?: boolean;
  hideOriginalSelectFrame?: boolean;
  portraitOffsetX?: number;
  portraitOffsetY?: number;
  portraitScale?: number;
  selectOffsetX?: number;
  selectOffsetY?: number;
  selectScale?: number;
  titleOffsetX?: number;
  titleOffsetY?: number;
  selectName?: string;
  selectDesc?: string;
  selectQuirks?: string;
  locales?: Record<string, MenuLocaleText>;
}

export interface MenuPortraitConfig {
  version: number;
  preserveAspect: boolean;
  selectPreserveAspect: boolean;
  pointFilter?: boolean;
  hideOriginalOutline: boolean;
  hideOriginalShine: boolean;
  hideOriginalSelectFrame: boolean;
  portraitOffsetX: number;
  portraitOffsetY: number;
  portraitScale: number;
  selectOffsetX: number;
  selectOffsetY: number;
  selectScale: number;
  titleOffsetX: number;
  titleOffsetY: number;
  selectName?: string;
  selectDesc?: string;
  selectQuirks?: string;
  locales?: Record<string, MenuLocaleText>;
  byCharacter?: Record<string, MenuPortraitSection>;
}

export type MenuTextureSlot =
  | "portrait"
  | "blink1"
  | "blink2"
  | "outline"
  | "shine"
  | "selectInner"
  | "selectFrame";

export interface MenuSlotProbe {
  slot: MenuTextureSlot;
  partName: string | null;
  relPath: string | null;
  fromSpeciesDir: boolean;
  width: number;
  height: number;
}

export interface MenuSlotPreviewResult {
  exists: boolean;
  relPath: string | null;
  width: number;
  height: number;
  origWidth: number;
  origHeight: number;
  rgbaB64: string;
}

export function loadMenuPortraitConfig(
  skinRoot: string,
  skinName: string,
): Promise<MenuPortraitConfig> {
  return callApi<MenuPortraitConfig>(
    "api_loadMenuPortraitConfig",
    "/api/menuPortrait/config/load",
    { skinRoot, skinName },
  );
}

export function saveMenuPortraitConfig(
  skinRoot: string,
  skinName: string,
  config: MenuPortraitConfig,
): Promise<MenuPortraitConfig> {
  return callApi<MenuPortraitConfig>(
    "api_saveMenuPortraitConfig",
    "/api/menuPortrait/config/save",
    { skinRoot, skinName, config },
  );
}

export function probeMenuSlots(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<MenuSlotProbe[]> {
  return callApi<MenuSlotProbe[]>("api_probeMenuSlots", "/api/menuPortrait/slots", {
    skinRoot,
    skinName,
    species: species?.trim() || null,
  });
}

export function loadMenuSlotPreview(
  skinRoot: string,
  skinName: string,
  species: string | null | undefined,
  slot: MenuTextureSlot,
  maxDim?: number | null,
): Promise<MenuSlotPreviewResult> {
  return callApi<MenuSlotPreviewResult>(
    "api_loadMenuSlotPreview",
    "/api/menuPortrait/slotPreview",
    { skinRoot, skinName, species: species?.trim() || null, slot, maxDim: maxDim ?? null },
  );
}
