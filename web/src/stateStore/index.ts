// 前端内存会话状态容器；持久化配置通过 workspacePersist 同步至 workspace.json。

import type { Orientation, PartCategory, ThemeConfig } from "./types";
import type { HeadVariant, PixelDiff } from "../apiClient";
import type { SymmetryMode } from "../shared/symmetry";
import { defaultTheme } from "./theme";

export type Tool =
  | "brush"
  | "eraser"
  | "pan"
  | "gradient"
  | "zoneBrush"
  | "fill"
  | "softBrush"
  | "crop";

export type Lang = "zh" | "en";

export interface AppliedDiff {
  partId: string;
  diff: PixelDiff;
  phase: "before" | "after";
}

export interface CanvasSizeInfo {
  partId: string;
  width: number;
  height: number;
}

export interface HistoryRecord {
  id: number;
  partId: string;
  tool:
    | "brush"
    | "eraser"
    | "gradient"
    | "fill"
    | "softBrush"
    | "transform"
    | "resizeCanvas"
    | "mergeLayers"
    | "undo"
    | "redo";
  rectW: number;
  rectH: number;
  timestamp: number;
}

export interface SessionState {
  currentSkinName: string | null;
  selectedPartName: string | null;
  selectedCategory: PartCategory | null;
  currentPartId: string | null;
  activeTool: Tool;
  brushSize: number;
  color: [number, number, number];
  alpha: number;
  theme: ThemeConfig;
  lastAppliedDiff: AppliedDiff | null;
  layerSnapshotVersion: number;
  assemblyOverrideVersion: number;
  partListVersion: number;
  accessoriesVersion: number;
  canvasSizeVersion: number;
  lastResizedCanvas: CanvasSizeInfo | null;
  showPixelGrid: boolean;
  showPivotCross: boolean;
  symmetryMode: SymmetryMode;
  symmetryLocked: boolean;
  symmetryAxisX2: number | null;
  symmetryAxisY2: number | null;
  symmetryCanvasW: number;
  symmetryCanvasH: number;
  woundSymmetryMode: SymmetryMode;
  woundSymmetryLocked: boolean;
  woundSymmetryAxisX2: number | null;
  woundSymmetryAxisY2: number | null;
  activeZoneId: number;
  eraserMode: "part" | "zone";
  history: HistoryRecord[];
  orientation: Orientation;
  expressionIndex: number;
  headVariant: HeadVariant;
  lang: Lang;
  shortcuts?: Record<string, string>;
  showMotionDebugPanel: boolean;
  showWingDebugPanel: boolean;
  showBloodPanel: boolean;
  autoSaveEnabled: boolean;
  autoSaveIntervalSec: number;
  /** `""` 表示尚未记住选择，切换脏部件时弹框询问。 */
  switchSaveBehavior: "ask" | "auto" | "save" | "";
  softBrushHardness: number;
  dirtyPartIds: string[];
  woundCompositeActive: boolean;
  woundSpecies: string;
  menuSpecies: string;
  woundViewVersion: number;
  menuPreviewVersion: number;
  dialogueVersion: number;
}

export interface Store<T> {
  getState(): T;
  setState(partial: Partial<T>): void;
  subscribe(listener: (state: T) => void): () => void;
}

export function createStore<T extends object>(initial: T): Store<T> {
  let state: T = initial;
  const listeners = new Set<(state: T) => void>();
  return {
    getState() {
      return state;
    },
    setState(partial) {
      state = { ...state, ...partial };
      for (const listener of listeners) listener(state);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

function buildInitialState(): SessionState {
  return {
    currentSkinName: null,
    selectedPartName: null,
    selectedCategory: null,
    currentPartId: null,
    activeTool: "brush",
    brushSize: 8,
    color: [0, 0, 0],
    alpha: 255,
    theme: defaultTheme(),
    lastAppliedDiff: null,
    layerSnapshotVersion: 0,
    assemblyOverrideVersion: 0,
    partListVersion: 0,
    accessoriesVersion: 0,
    canvasSizeVersion: 0,
    lastResizedCanvas: null,
    showPixelGrid: true,
    showPivotCross: true,
    symmetryMode: "none",
    symmetryLocked: false,
    symmetryAxisX2: null,
    symmetryAxisY2: null,
    symmetryCanvasW: 0,
    symmetryCanvasH: 0,
    woundSymmetryMode: "none",
    woundSymmetryLocked: false,
    woundSymmetryAxisX2: null,
    woundSymmetryAxisY2: null,
    activeZoneId: 1,
    eraserMode: "part",
    history: [],
    orientation: "front",
    expressionIndex: 0,
    headVariant: "default",
    lang: "zh",
    showMotionDebugPanel: true,
    showWingDebugPanel: false,
    showBloodPanel: false,
    autoSaveEnabled: false,
    autoSaveIntervalSec: 60,
    switchSaveBehavior: "",
    softBrushHardness: 128,
    dirtyPartIds: [],
    woundCompositeActive: false,
    woundSpecies: "",
    menuSpecies: "",
    woundViewVersion: 0,
    menuPreviewVersion: 0,
    dialogueVersion: 0,
  };
}

export const sessionStore: Store<SessionState> = createStore(buildInitialState());

const HISTORY_MAX = 50;
let historyIdSeq = 0;

export function pushHistoryRecord(record: Omit<HistoryRecord, "id" | "timestamp">): void {
  const cur = sessionStore.getState().history;
  const next: HistoryRecord = {
    id: ++historyIdSeq,
    timestamp: Date.now(),
    ...record,
  };
  const trimmed = cur.length >= HISTORY_MAX
    ? [...cur.slice(cur.length - HISTORY_MAX + 1), next]
    : [...cur, next];
  sessionStore.setState({ history: trimmed });
}

export interface ParsedPartId {
  skinName: string;
  category: PartCategory;
  partName: string;
}

const VALID_CATEGORIES = new Set<string>([
  "Body",
  "Head",
  "Wings",
  "Accessories",
  "Blood",
  "WoundView",
  "Menu",
]);

/** 解析 `skinName::Category::partName` 会话键；`WoundView` / `Menu` 允许两段物种前缀。 */
export function parsePartId(partId: string): ParsedPartId | null {
  const parts = partId.split("::");
  if (parts.length !== 3) return null;
  const [skinName, category, partName] = parts;
  if (!skinName || !partName || !VALID_CATEGORIES.has(category)) return null;
  if (skinName.includes("..") || skinName.includes("/") || skinName.includes("\\")) return null;
  if (partName.includes("..") || partName.includes("\\")) return null;
  if (partName.includes("/")) {
    if (category !== "WoundView" && category !== "Menu") return null;
    const segments = partName.split("/");
    if (segments.length !== 2 || !segments[0] || !segments[1]) return null;
  }
  return { skinName, category: category as PartCategory, partName };
}

export function partIdToTargetPath(skinRoot: string, partId: string): string | null {
  const parsed = parsePartId(partId);
  if (!parsed) return null;
  return `${skinRoot}/${parsed.skinName}/${parsed.category}/${parsed.partName}.png`;
}

// 每个部件维护单调脏版本号，防止异步保存返回时清掉保存期间新产生的改动。
const dirtyRevisions = new Map<string, number>();

export function getPartDirtyRevision(partId: string): number {
  return dirtyRevisions.get(partId) ?? 0;
}

export function markPartDirty(partId: string): void {
  if (!partId) return;
  dirtyRevisions.set(partId, (dirtyRevisions.get(partId) ?? 0) + 1);
  const list = sessionStore.getState().dirtyPartIds;
  if (list.includes(partId)) return;
  sessionStore.setState({ dirtyPartIds: [...list, partId] });
}

/** 清除部件脏标记；若传入 `expectedRevision` 且期间产生新编辑则保留脏态。 */
export function markPartClean(partId: string, expectedRevision?: number): void {
  if (expectedRevision !== undefined && getPartDirtyRevision(partId) !== expectedRevision) {
    return;
  }
  const list = sessionStore.getState().dirtyPartIds;
  if (!list.includes(partId)) return;
  sessionStore.setState({ dirtyPartIds: list.filter((id) => id !== partId) });
}

export function isPartDirty(partId: string | null): boolean {
  if (!partId) return false;
  return sessionStore.getState().dirtyPartIds.includes(partId);
}

export function bumpLayerSnapshotVersion(): void {
  const v = sessionStore.getState().layerSnapshotVersion ?? 0;
  sessionStore.setState({ layerSnapshotVersion: v + 1 });
}

export function bumpAssemblyOverrideVersion(): void {
  const v = sessionStore.getState().assemblyOverrideVersion ?? 0;
  sessionStore.setState({ assemblyOverrideVersion: v + 1 });
}

export function bumpPartListVersion(): void {
  const v = sessionStore.getState().partListVersion ?? 0;
  sessionStore.setState({ partListVersion: v + 1 });
}

export function bumpAccessoriesVersion(): void {
  const v = sessionStore.getState().accessoriesVersion ?? 0;
  sessionStore.setState({ accessoriesVersion: v + 1 });
}

export function setShowPixelGrid(showPixelGrid: boolean): void {
  sessionStore.setState({ showPixelGrid });
}

export function setShowPivotCross(showPivotCross: boolean): void {
  sessionStore.setState({ showPivotCross });
}

export function bumpCanvasSizeVersion(info?: CanvasSizeInfo): void {
  const v = sessionStore.getState().canvasSizeVersion ?? 0;
  sessionStore.setState({
    canvasSizeVersion: v + 1,
    ...(info ? { lastResizedCanvas: info } : {}),
  });
}

export function bumpWoundViewVersion(): void {
  const v = sessionStore.getState().woundViewVersion ?? 0;
  sessionStore.setState({ woundViewVersion: v + 1 });
}

export function bumpMenuPreviewVersion(): void {
  const v = sessionStore.getState().menuPreviewVersion ?? 0;
  sessionStore.setState({ menuPreviewVersion: v + 1 });
}

export function bumpDialogueVersion(): void {
  const v = sessionStore.getState().dialogueVersion ?? 0;
  sessionStore.setState({ dialogueVersion: v + 1 });
}

export {
  cycleActiveSymmetryMode,
  getMainSymmetrySpec,
  getWoundSymmetrySpec,
  resetSymmetryAxis,
  resetWoundSymmetryAxis,
  setSymmetryAxis,
  setSymmetryLocked,
  setSymmetryMode,
  setSymmetryWorkspacePath,
  setWoundSymmetryAxis,
  setWoundSymmetryLocked,
  setWoundSymmetryMode,
  syncSymmetryForPart,
} from "./symmetryState";

export {
  getActivePaintSurface,
  getDirtyPaintSurfaces,
  registerPaintSurface,
  type PaintSurfaceHandler,
} from "./surfaceRegistry";

/** 统一校验柔笔刷硬度为合法 u8（0..255）；兼容历史工作区保存的 (0, 1) 浮点值。 */
export function normalizeSoftBrushHardness(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return 128;
  if (value > 0 && value < 1) {
    return Math.max(0, Math.min(255, Math.round(value * 255)));
  }
  return Math.max(0, Math.min(255, Math.round(value)));
}
