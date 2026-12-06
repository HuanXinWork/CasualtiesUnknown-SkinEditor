// 对称绘画会话状态管理：按 partId 记忆主画布自定义轴、尺寸变更自动钳位，以及模式/锁轴持久化。

import {
  buildSymmetrySpec,
  clampDraggableAxis2,
  cycleSymmetryMode,
  type SymmetryMode,
  type SymmetrySpec,
} from "../shared/symmetry";
import { sessionStore } from "./index";
import { updateWorkspaceSettings } from "./workspacePersist";

const DEFAULT_WORKSPACE_PATH = "data/workspace.json";

interface SavedPartAxis {
  axisX2: number | null;
  axisY2: number | null;
}

const partAxisMemory = new Map<string, SavedPartAxis>();
let activeWorkspacePath = DEFAULT_WORKSPACE_PATH;

export function setSymmetryWorkspacePath(path: string): void {
  if (path) activeWorkspacePath = path;
}

export function setSymmetryMode(mode: SymmetryMode, workspacePath = activeWorkspacePath): void {
  if (sessionStore.getState().symmetryMode === mode) return;
  sessionStore.setState({ symmetryMode: mode });
  updateWorkspaceSettings(workspacePath, { symmetryMode: mode });
}

export function setSymmetryLocked(locked: boolean, workspacePath = activeWorkspacePath): void {
  if (sessionStore.getState().symmetryLocked === locked) return;
  sessionStore.setState({ symmetryLocked: locked });
  updateWorkspaceSettings(workspacePath, { symmetryLocked: locked });
}

export function setSymmetryAxis(
  partId: string | null,
  axisX2: number | null,
  axisY2: number | null,
): void {
  if (partId) {
    if (axisX2 === null && axisY2 === null) {
      partAxisMemory.delete(partId);
    } else {
      partAxisMemory.set(partId, { axisX2, axisY2 });
    }
  }
  const st = sessionStore.getState();
  if (st.symmetryAxisX2 !== axisX2 || st.symmetryAxisY2 !== axisY2) {
    sessionStore.setState({ symmetryAxisX2: axisX2, symmetryAxisY2: axisY2 });
  }
}

export function resetSymmetryAxis(partId: string | null = sessionStore.getState().currentPartId): void {
  setSymmetryAxis(partId, null, null);
}

/** 切换部件或画布尺寸变更时调用：还原该部件会话内自定义轴并按最新尺寸安全钳位。 */
export function syncSymmetryForPart(partId: string | null, width: number, height: number): void {
  const st = sessionStore.getState();
  if (!partId || width <= 0 || height <= 0) {
    if (
      st.symmetryCanvasW !== 0 ||
      st.symmetryCanvasH !== 0 ||
      st.symmetryAxisX2 !== null ||
      st.symmetryAxisY2 !== null
    ) {
      sessionStore.setState({
        symmetryCanvasW: 0,
        symmetryCanvasH: 0,
        symmetryAxisX2: null,
        symmetryAxisY2: null,
      });
    }
    return;
  }
  const saved = partAxisMemory.get(partId);
  const nextX = saved?.axisX2 != null ? clampDraggableAxis2(saved.axisX2, width) : null;
  const nextY = saved?.axisY2 != null ? clampDraggableAxis2(saved.axisY2, height) : null;
  if (saved && (nextX !== saved.axisX2 || nextY !== saved.axisY2)) {
    partAxisMemory.set(partId, { axisX2: nextX, axisY2: nextY });
  }
  if (
    st.symmetryCanvasW !== width ||
    st.symmetryCanvasH !== height ||
    st.symmetryAxisX2 !== nextX ||
    st.symmetryAxisY2 !== nextY
  ) {
    sessionStore.setState({
      symmetryCanvasW: width,
      symmetryCanvasH: height,
      symmetryAxisX2: nextX,
      symmetryAxisY2: nextY,
    });
  }
}

export function setWoundSymmetryMode(mode: SymmetryMode, workspacePath = activeWorkspacePath): void {
  if (sessionStore.getState().woundSymmetryMode === mode) return;
  sessionStore.setState({ woundSymmetryMode: mode });
  updateWorkspaceSettings(workspacePath, { woundSymmetryMode: mode });
}

export function setWoundSymmetryLocked(locked: boolean, workspacePath = activeWorkspacePath): void {
  if (sessionStore.getState().woundSymmetryLocked === locked) return;
  sessionStore.setState({ woundSymmetryLocked: locked });
  updateWorkspaceSettings(workspacePath, { woundSymmetryLocked: locked });
}

export function setWoundSymmetryAxis(axisX2: number | null, axisY2: number | null): void {
  const st = sessionStore.getState();
  if (st.woundSymmetryAxisX2 !== axisX2 || st.woundSymmetryAxisY2 !== axisY2) {
    sessionStore.setState({ woundSymmetryAxisX2: axisX2, woundSymmetryAxisY2: axisY2 });
  }
}

export function resetWoundSymmetryAxis(): void {
  setWoundSymmetryAxis(null, null);
}

/** 快捷键 `M` 与顶栏复用：根据当前激活画布（单件 / 医疗组合）循环切换对称模式。 */
export function cycleActiveSymmetryMode(workspacePath = activeWorkspacePath): SymmetryMode {
  const st = sessionStore.getState();
  if (st.woundCompositeActive) {
    const next = cycleSymmetryMode(st.woundSymmetryMode);
    setWoundSymmetryMode(next, workspacePath);
    return next;
  }
  const next = cycleSymmetryMode(st.symmetryMode);
  setSymmetryMode(next, workspacePath);
  return next;
}

export function getMainSymmetrySpec(width: number, height: number): SymmetrySpec | undefined {
  const st = sessionStore.getState();
  return buildSymmetrySpec(
    { mode: st.symmetryMode, axisX2: st.symmetryAxisX2, axisY2: st.symmetryAxisY2 },
    width,
    height,
  );
}

export function getWoundSymmetrySpec(width: number, height: number): SymmetrySpec | undefined {
  const st = sessionStore.getState();
  return buildSymmetrySpec(
    {
      mode: st.woundSymmetryMode,
      axisX2: st.woundSymmetryAxisX2,
      axisY2: st.woundSymmetryAxisY2,
    },
    width,
    height,
  );
}
