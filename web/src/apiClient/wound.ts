// 医疗面板配置（`WoundView/woundview.json`）与全身直绘合成画布 API 客户端。

import { callApi } from "./index";
import type { SymmetrySpec } from "../shared/symmetry";

export interface WoundLocaleEntry {
  speciesLabel?: string;
}

export interface WoundViewSection {
  panelColor?: string;
  panelAccentColor?: string;
  panelTextColor?: string;
  panelCritTextColor?: string;
  coloredMuscleDamageTint?: boolean;
  speciesLabel?: string;
  locales?: Record<string, WoundLocaleEntry>;
}

export interface WoundViewConfig {
  version: number;
  panelColor?: string;
  panelAccentColor?: string;
  panelTextColor?: string;
  panelCritTextColor?: string;
  coloredMuscleDamageTint: boolean;
  speciesLabel?: string;
  locales?: Record<string, WoundLocaleEntry>;
  byCharacter?: Record<string, WoundViewSection>;
}

export interface WoundBufferPatch {
  key: string;
  width: number;
  height: number;
  rgbaB64: string;
  colored: boolean;
}

export interface WoundPartState {
  id: string;
  midName: string;
  outName: string;
  width: number;
  height: number;
  baseW: number;
  baseH: number;
  expandW: number | null;
  expandH: number | null;
  expanded: boolean;
  cx: number;
  cy: number;
  paired: boolean;
  zOrder: number;
  colored: boolean;
}

export interface WoundCompositeResponse {
  sessionKey: string;
  canvasWidth: number;
  canvasHeight: number;
  centerX: number;
  centerY: number;
  parts: WoundPartState[];
  buffers: WoundBufferPatch[];
  dirtyFiles: string[];
  canUndo: boolean;
  canRedo: boolean;
  hitPart: string | null;
  hitLocalX: number | null;
  hitLocalY: number | null;
}

export type WoundCompositeTool = "brush" | "softBrush" | "eraser" | "fill";
export type WoundCompositeChannel = "middle" | "outline" | "disfigured" | "eyegone";

export interface WoundCompositePoint {
  x: number;
  y: number;
}

export interface WoundCompositePaintParams {
  skinRoot: string;
  skinName: string;
  species?: string | null;
  tool: WoundCompositeTool;
  channel: WoundCompositeChannel;
  points: WoundCompositePoint[];
  color: [number, number, number, number];
  radius: number;
  hardness?: number | null;
  lockedPart?: string | null;
  mirror: boolean;
  symmetry?: SymmetrySpec;
}

export interface WoundCompositeOkResult {
  ok: boolean;
}

export interface WoundCompositeEndStrokeResult {
  canUndo: boolean;
  canRedo: boolean;
  dirtyFiles: string[];
}

export interface WoundCompositeSaveResult {
  savedFiles: string[];
}

function optStr(val?: string | null): string | null {
  const trimmed = val?.trim();
  return trimmed ? trimmed : null;
}

/** 解码后端返回的 Base64 RGBA 字节流，供离屏 `ImageData` 直接上屏。 */
export function decodeRgbaB64(b64: string): Uint8ClampedArray {
  if (!b64) return new Uint8ClampedArray(0);
  const bin = atob(b64);
  const out = new Uint8ClampedArray(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

export function loadWoundViewConfig(skinRoot: string, skinName: string): Promise<WoundViewConfig> {
  return callApi<WoundViewConfig>("api_loadWoundViewConfig", "/api/woundView/config/load", {
    skinRoot,
    skinName,
  });
}

export function saveWoundViewConfig(
  skinRoot: string,
  skinName: string,
  config: WoundViewConfig,
): Promise<WoundViewConfig> {
  return callApi<WoundViewConfig>("api_saveWoundViewConfig", "/api/woundView/config/save", {
    skinRoot,
    skinName,
    config,
  });
}

export function loadWoundComposite(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_loadWoundComposite",
    "/api/woundView/composite/load",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function woundCompositeBeginStroke(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeOkResult> {
  return callApi<WoundCompositeOkResult>(
    "api_woundCompositeBeginStroke",
    "/api/woundView/composite/beginStroke",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function woundCompositePaint(
  params: WoundCompositePaintParams,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_woundCompositePaint",
    "/api/woundView/composite/paint",
    {
      ...params,
      species: optStr(params.species),
      hardness: params.hardness ?? null,
      lockedPart: optStr(params.lockedPart),
    },
  );
}

export function woundCompositeEndStroke(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeEndStrokeResult> {
  return callApi<WoundCompositeEndStrokeResult>(
    "api_woundCompositeEndStroke",
    "/api/woundView/composite/endStroke",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function woundCompositeExpandPart(
  skinRoot: string,
  skinName: string,
  species: string | null | undefined,
  partId: string,
  expand: boolean,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_woundCompositeExpandPart",
    "/api/woundView/composite/expandPart",
    { skinRoot, skinName, species: optStr(species), partId, expand },
  );
}

export function woundCompositeGenerateOutline(
  skinRoot: string,
  skinName: string,
  species: string | null | undefined,
  partIds: string[] | null | undefined,
  mirror: boolean,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_woundCompositeGenerateOutline",
    "/api/woundView/composite/generateOutline",
    { skinRoot, skinName, species: optStr(species), partIds: partIds ?? null, mirror },
  );
}

export function woundCompositeUndo(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_woundCompositeUndo",
    "/api/woundView/composite/undo",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function woundCompositeRedo(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_woundCompositeRedo",
    "/api/woundView/composite/redo",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function woundCompositeSave(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeSaveResult> {
  return callApi<WoundCompositeSaveResult>(
    "api_woundCompositeSave",
    "/api/woundView/composite/save",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function woundCompositeDiscard(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<WoundCompositeResponse> {
  return callApi<WoundCompositeResponse>(
    "api_woundCompositeDiscard",
    "/api/woundView/composite/discard",
    { skinRoot, skinName, species: optStr(species) },
  );
}
