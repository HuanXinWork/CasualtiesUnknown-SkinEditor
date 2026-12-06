// 医疗组合画布（264×248 逻辑空间）对称轴工具栏控件、轴线拖拽与镜像笔刷虚影封装。

import {
  cursorForSymmetryHit,
  drawSymmetryBrushGhosts,
  drawSymmetryOverlay,
  hitTestSymmetryAxis,
  snapAxis2FromPixel,
  type SymmetryAxisState,
  type SymmetryHitKind,
} from "../shared/symmetry";
import { mountSymmetryControls } from "../shared/symmetryControls";
import { currentBindings } from "../shortcuts";
import {
  getWoundSymmetrySpec,
  resetWoundSymmetryAxis,
  sessionStore,
  setWoundSymmetryAxis,
  setWoundSymmetryLocked,
  setWoundSymmetryMode,
} from "../stateStore";

import {
  getWoundState,
  OVERLAY_DISFIGURED,
  OVERLAY_EYE_GONE,
  resolvePartBuffer,
  slotTopLeft,
} from "./sharedCache";

export interface CompositeSymmetryLayout {
  ox: number;
  oy: number;
  dw: number;
  dh: number;
  zoom: number;
  width: number;
  height: number;
}

export interface CompositeSymmetryOptions {
  toolbarHost: HTMLElement;
  displayCanvas: HTMLCanvasElement;
  getLayout: () => CompositeSymmetryLayout;
  isLoaded: () => boolean;
  isBusy: () => boolean;
  onUpdateCursor: () => void;
  onScheduleDraw: () => void;
}

export interface CompositeSymmetryController {
  handleMouseDown(event: MouseEvent): boolean;
  handleMouseMove(event: MouseEvent): void;
  handleMouseLeave(): void;
  isDragging(): boolean;
  getCursorOverride(): string | null;
  drawOverlay(
    ctx: CanvasRenderingContext2D,
    ox: number,
    oy: number,
    zoom: number,
    dpr: number,
    hoverPos: { x: number; y: number } | null,
    activeTool: string,
    brushSize: number,
    showGhost: boolean,
  ): void;
  refresh(): void;
  destroy(): void;
}

function readAxisState(): SymmetryAxisState {
  const st = sessionStore.getState();
  return {
    mode: st.woundSymmetryMode,
    locked: st.woundSymmetryLocked,
    axisX2: st.woundSymmetryAxisX2,
    axisY2: st.woundSymmetryAxisY2,
  };
}

export function createCompositeSymmetryController(
  opts: CompositeSymmetryOptions,
): CompositeSymmetryController {
  const {
    toolbarHost,
    displayCanvas,
    getLayout,
    isLoaded,
    isBusy,
    onUpdateCursor,
    onScheduleDraw,
  } = opts;

  let hoverHit: SymmetryHitKind = null;
  let dragHit: SymmetryHitKind = null;
  let dragStartAxis: { x2: number | null; y2: number | null } | null = null;

  const controls = mountSymmetryControls(toolbarHost, {
    showLabel: true,
    compact: true,
    getState: () => {
      const st = sessionStore.getState();
      const layout = getLayout();
      return {
        mode: st.woundSymmetryMode,
        locked: st.woundSymmetryLocked,
        axisX2: st.woundSymmetryAxisX2,
        axisY2: st.woundSymmetryAxisY2,
        width: layout.width,
        height: layout.height,
        shortcutHint: currentBindings()["symmetry.cycle"],
      };
    },
    onModeChange: (mode) => setWoundSymmetryMode(mode),
    onLockedChange: (locked) => setWoundSymmetryLocked(locked),
    onResetAxis: () => resetWoundSymmetryAxis(),
  });

  function hitTestEvent(event: MouseEvent): SymmetryHitKind {
    if (!isLoaded()) return null;
    const tool = sessionStore.getState().activeTool as string;
    if (tool === "pan" || tool === "eyedropper") return null;
    const rect = displayCanvas.getBoundingClientRect();
    const { ox, oy, dw, dh, width, height } = getLayout();
    return hitTestSymmetryAxis(
      event.clientX - rect.left - ox,
      event.clientY - rect.top - oy,
      dw,
      dh,
      width,
      height,
      readAxisState(),
    );
  }

  function updateAxisFromEvent(event: MouseEvent): void {
    if (!dragHit) return;
    const rect = displayCanvas.getBoundingClientRect();
    const { ox, oy, zoom, width, height } = getLayout();
    if (zoom <= 0 || width <= 0 || height <= 0) return;
    const st = sessionStore.getState();
    let nextX = st.woundSymmetryAxisX2;
    let nextY = st.woundSymmetryAxisY2;
    if (dragHit === "x" || dragHit === "xy") {
      nextX = snapAxis2FromPixel((event.clientX - rect.left - ox) / zoom, width);
    }
    if (dragHit === "y" || dragHit === "xy") {
      nextY = snapAxis2FromPixel((event.clientY - rect.top - oy) / zoom, height);
    }
    setWoundSymmetryAxis(nextX, nextY);
    controls.refresh();
    onScheduleDraw();
  }

  function onWinMove(event: MouseEvent): void {
    if (!dragHit) return;
    event.preventDefault();
    updateAxisFromEvent(event);
  }

  function stopDrag(restoreSnapshot = false): void {
    if (!dragHit) return;
    const snap = dragStartAxis;
    dragHit = null;
    dragStartAxis = null;
    if (restoreSnapshot && snap) {
      setWoundSymmetryAxis(snap.x2, snap.y2);
      controls.refresh();
    }
    onUpdateCursor();
    onScheduleDraw();
  }

  function onWinMouseUp(): void {
    stopDrag(false);
  }

  function onWinMouseDown(event: MouseEvent): void {
    if (!dragHit || event.button === 0) return;
    event.preventDefault();
    event.stopPropagation();
    stopDrag(true);
  }

  function onWinContextMenu(event: MouseEvent): void {
    if (!dragHit) return;
    event.preventDefault();
    stopDrag(true);
  }

  function onWinKeyDown(event: KeyboardEvent): void {
    if (!dragHit || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    stopDrag(true);
  }

  function onWinBlur(): void {
    stopDrag(false);
  }

  function onDblClick(event: MouseEvent): void {
    if (isBusy() || event.altKey) return;
    const hit = hitTestEvent(event);
    if (!hit) return;
    event.preventDefault();
    const st = sessionStore.getState();
    if (hit === "xy") {
      resetWoundSymmetryAxis();
    } else if (hit === "x") {
      setWoundSymmetryAxis(null, st.woundSymmetryAxisY2);
    } else {
      setWoundSymmetryAxis(st.woundSymmetryAxisX2, null);
    }
    controls.refresh();
    onScheduleDraw();
  }

  displayCanvas.addEventListener("dblclick", onDblClick);
  window.addEventListener("mousemove", onWinMove);
  window.addEventListener("mouseup", onWinMouseUp);
  window.addEventListener("mousedown", onWinMouseDown, true);
  window.addEventListener("contextmenu", onWinContextMenu, true);
  window.addEventListener("keydown", onWinKeyDown, true);
  window.addEventListener("blur", onWinBlur);

  /** 按当前通道的实际贴图尺寸计算可落笔槽位包围盒（与后端 `resolveHit` / `hitTestWoundComposite` 对齐）。 */
  function getActiveChannelBounds(): Array<[number, number, number, number]> {
    const ws = getWoundState();
    if (!ws.loaded || ws.parts.length === 0) return [];
    if (ws.channel === "disfigured" || ws.channel === "eyegone") {
      const key = ws.channel === "disfigured" ? OVERLAY_DISFIGURED : OVERLAY_EYE_GONE;
      const head = ws.parts.find((p) => p.id === "head");
      const buf = ws.buffers.get(key);
      if (!head || !buf) return [];
      const [rx, ry] = slotTopLeft(head.cx, head.cy, buf.w, buf.h, ws.centerX, ws.centerY);
      return [[rx, ry, rx + buf.w, ry + buf.h]];
    }
    const boxes: Array<[number, number, number, number]> = [];
    for (const part of ws.parts) {
      if (ws.lockedPart && part.id !== ws.lockedPart) continue;
      const baseKey = ws.channel === "outline" ? part.outName : part.midName;
      const sides: Array<[number, boolean]> = part.paired
        ? [[part.cx, false], [-part.cx, true]]
        : [[part.cx, false]];
      for (const [scx, isRight] of sides) {
        const { buf } = resolvePartBuffer(ws.buffers, baseKey, isRight, ws.mirror);
        if (!buf) continue;
        const [rx, ry] = slotTopLeft(scx, part.cy, buf.w, buf.h, ws.centerX, ws.centerY);
        boxes.push([rx, ry, rx + buf.w, ry + buf.h]);
      }
    }
    return boxes;
  }

  return {
    isDragging(): boolean {
      return dragHit !== null;
    },

    handleMouseDown(event: MouseEvent): boolean {
      if (dragHit) {
        event.preventDefault();
        if (event.button !== 0) stopDrag(true);
        return true;
      }
      if (event.button !== 0 || event.altKey || isBusy()) return false;
      const hit = hitTestEvent(event);
      if (!hit) return false;
      event.preventDefault();
      const st = sessionStore.getState();
      dragStartAxis = { x2: st.woundSymmetryAxisX2, y2: st.woundSymmetryAxisY2 };
      dragHit = hit;
      hoverHit = hit;
      onUpdateCursor();
      updateAxisFromEvent(event);
      return true;
    },

    handleMouseMove(event: MouseEvent): void {
      if (dragHit) return;
      const next = isBusy() || event.altKey ? null : hitTestEvent(event);
      if (next !== hoverHit) {
        hoverHit = next;
        onUpdateCursor();
        onScheduleDraw();
      }
    },

    handleMouseLeave(): void {
      if (hoverHit !== null) {
        hoverHit = null;
        if (!dragHit) onUpdateCursor();
        onScheduleDraw();
      }
    },

    getCursorOverride(): string | null {
      return cursorForSymmetryHit(dragHit ?? hoverHit);
    },

    drawOverlay(ctx, ox, oy, zoom, dpr, hoverPos, activeTool, brushSize, showGhost): void {
      const { width, height } = getLayout();
      const axisState = readAxisState();
      if (axisState.mode === "none" || width <= 0 || height <= 0) return;
      const scale = zoom * dpr;
      drawSymmetryOverlay(ctx, {
        width,
        height,
        originX: ox * dpr,
        originY: oy * dpr,
        scaleX: scale,
        scaleY: scale,
        unitScale: dpr,
        spec: axisState,
        hoverHit,
        dragHit,
      });

      if (!showGhost || !hoverPos || dragHit || hoverHit) return;
      const spec = getWoundSymmetrySpec(width, height);
      const kind =
        activeTool === "fill" ? "point" : activeTool === "softBrush" ? "circle" : "rect";
      const channelBoxes = getActiveChannelBounds();
      if (channelBoxes.length === 0) return;
      drawSymmetryBrushGhosts(ctx, {
        width,
        height,
        originX: ox * dpr,
        originY: oy * dpr,
        scaleX: scale,
        scaleY: scale,
        unitScale: dpr,
        cx: hoverPos.x,
        cy: hoverPos.y,
        size: brushSize,
        kind,
        spec,
        includePrimary: false,
        shouldDrawRect: (x0, y0, x1, y1) =>
          channelBoxes.some(([bx0, by0, bx1, by1]) => x0 < bx1 && x1 > bx0 && y0 < by1 && y1 > by0),
        shouldDrawCircle: (sx, sy, sz) => {
          const r = sz * 0.5;
          const cxF = sx + 0.5;
          const cyF = sy + 0.5;
          return channelBoxes.some(([bx0, by0, bx1, by1]) => {
            const nx = Math.max(bx0, Math.min(bx1, cxF));
            const ny = Math.max(by0, Math.min(by1, cyF));
            return (cxF - nx) ** 2 + (cyF - ny) ** 2 <= r * r;
          });
        },
        shouldDrawPoint: (sx, sy) =>
          channelBoxes.some(([bx0, by0, bx1, by1]) => sx >= bx0 && sx < bx1 && sy >= by0 && sy < by1),
      });
    },

    refresh(): void {
      const st = sessionStore.getState();
      if (st.woundSymmetryLocked || st.woundSymmetryMode === "none") {
        hoverHit = null;
        dragHit = null;
        dragStartAxis = null;
      }
      controls.refresh();
    },

    destroy(): void {
      displayCanvas.removeEventListener("dblclick", onDblClick);
      window.removeEventListener("mousemove", onWinMove);
      window.removeEventListener("mouseup", onWinMouseUp);
      window.removeEventListener("mousedown", onWinMouseDown, true);
      window.removeEventListener("contextmenu", onWinContextMenu, true);
      window.removeEventListener("keydown", onWinKeyDown, true);
      window.removeEventListener("blur", onWinBlur);
      controls.destroy();
    },
  };
}
