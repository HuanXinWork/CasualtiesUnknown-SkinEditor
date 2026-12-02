// 内置「一键默认生成」引擎 API 客户端（对齐 `src-tauri/src/autoGen/mod.rs` 与 `palette.rs`）。

import { callApi } from "./index";

export interface SuggestedPanelColors {
  hasValidPalette: boolean;
  panelColor: string;
  panelAccentColor: string;
  panelTextColor: string;
  panelCritTextColor: string;
  primaryFurHex: string;
  hasWings: boolean;
}

export interface AutoGenResult {
  writtenFiles: string[];
  skippedFiles: string[];
  suggestedColors?: SuggestedPanelColors | null;
  hasWings: boolean;
  warnings: string[];
}

export interface GenerateMenuPortraitsParams {
  skinRoot: string;
  skinName: string;
  species?: string | null;
  poseSpecies?: string | null;
  includeMenu: boolean;
  includeSelect: boolean;
  hiRes2x: boolean;
  overwriteExisting: boolean;
}

function optStr(val?: string | null): string | null {
  const trimmed = val?.trim();
  return trimmed ? trimmed : null;
}

export function suggestWoundPanelColors(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<SuggestedPanelColors> {
  return callApi<SuggestedPanelColors>(
    "api_suggestWoundPanelColors",
    "/api/autoGen/woundColors",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function generateWoundViewAssets(
  skinRoot: string,
  skinName: string,
  species: string | null | undefined,
  overwriteExisting: boolean,
  updateColors: boolean,
): Promise<AutoGenResult> {
  return callApi<AutoGenResult>("api_generateWoundViewAssets", "/api/autoGen/woundView", {
    skinRoot,
    skinName,
    species: optStr(species),
    overwriteExisting,
    updateColors,
  });
}

export function resetWoundViewToExp(
  skinRoot: string,
  skinName: string,
  species?: string | null,
): Promise<AutoGenResult> {
  return callApi<AutoGenResult>(
    "api_resetWoundViewToExp",
    "/api/autoGen/woundViewReset",
    { skinRoot, skinName, species: optStr(species) },
  );
}

export function generateMenuPortraits(
  params: GenerateMenuPortraitsParams,
): Promise<AutoGenResult> {
  return callApi<AutoGenResult>("api_generateMenuPortraits", "/api/autoGen/menuPortraits", {
    ...params,
    species: optStr(params.species),
    poseSpecies: optStr(params.poseSpecies),
  });
}
