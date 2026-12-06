// 主编辑画布对称轴交互控制器：拖拽吸附、双击居中、锁轴穿透、悬停镜像虚影与渐变向量预览。

import {
  cursorForSymmetryHit,
  drawSymmetryBrushGhosts,
  drawSymmetryGradientPreview,
  drawSymmetryOverlay,
  hitTestSymmetryAxis,
  snapAxis2FromPixel,
  type SymmetryAxisState,
  type SymmetryHitKind,
} from "../shared/symmetry";
import {
  getMainSymmetrySpec,
  resetSymmetryAxis,
  sessionStore,
  setSymmetryAxis,
} from "../stateStore";
import { cursorForTool } from "./canvasHelpers";

export interface EditorSymmetryOptions {
  canvas: HTMLCanvasElement;
  stageEl: HTMLElement;
  gridEl: HTMLElement;
  sourceCtx?: CanvasRenderingContext2D | null;
  getPartId: () => string | null;
  getDimensions: () => { width: number; height: number };
  isBusy: () => boolean;
  requestRedraw: () => void;
}

export interface EditorSymmetryController {
  handleMouseDown(event: MouseEvent): boolean;
  handleStageMove(event: MouseEvent, cx: number, cy: number): void;
  isDragging(): boolean;
  setGradientPreview(x0: number, y0: number, x1: number, y1: number): void;
  clearGradientPreview(): void;
  syncCursor(): void;
  needsOverlay(): boolean;
  drawOverlay(ctx: CanvasRenderingContext2D, bufW: number, bufH: number, unitScale: number): void;
  destroy(): void;
}

function readAxisState(): SymmetryAxisState {
  const st = sessionStore.getState();
  return {
    mode: st.symmetryMode,
    locked: st.symmetryLocked,
    axisX2: st.symmetryAxisX2,
    axisY2: st.symmetryAxisY2,
  };
}

export function createEditorSymmetryController(
  opts: EditorSymmetryOptions,
): EditorSymmetryController {
  const { canvas, stageEl, gridEl, sourceCtx, getPartId, getDimensions, isBusy, requestRedraw } = opts;

  let hoverHit: SymmetryHitKind = null;
  let dragHit: SymmetryHitKind = null;
  let dragStartAxis: { x2: number | null; y2: number | null } | null = null;
  let hoverPixel: { cx: number; cy: number } | null = null;
  let gradientVec: { x0: number; y0: number; x1: number; y1: number } | null = null;

  function hitTestEvent(event: MouseEvent): SymmetryHitKind {
    const { width, height } = getDimensions();
    if (!getPartId() || width <= 0 || height <= 0) return null;
    const tool = sessionStore.getState().activeTool;
    if (tool === "pan" || tool === "crop") return null;
    const rect = canvas.getBoundingClientRect();
    return hitTestSymmetryAxis(
      event.clientX - rect.left,
      event.clientY - rect.top,
      rect.width,
      rect.height,
      width,
      height,
      readAxisState(),
    );
  }

  function applyCursor(): void {
    const override = cursorForSymmetryHit(dragHit ?? hoverHit);
    if (override) {
      gridEl.style.cursor = override;
      return;
    }
    const tool = sessionStore.getState().activeTool;
    gridEl.style.cursor = cursorForTool(tool, false);
  }

  function updateAxisFromEvent(event: MouseEvent): void {
    if (!dragHit) return;
    const { width, height } = getDimensions();
    const rect = canvas.getBoundingClientRect();
    if (width <= 0 || height <= 0 || rect.width <= 0 || rect.height <= 0) return;
    const st = sessionStore.getState();
    let nextX = st.symmetryAxisX2;
    let nextY = st.symmetryAxisY2;
    if (dragHit === "x" || dragHit === "xy") {
      const rawPxX = ((event.clientX - rect.left) / rect.width) * width;
      nextX = snapAxis2FromPixel(rawPxX, width);
    }
    if (dragHit === "y" || dragHit === "xy") {
      const rawPxY = ((event.clientY - rect.top) / rect.height) * height;
      nextY = snapAxis2FromPixel(rawPxY, height);
    }
    setSymmetryAxis(getPartId(), nextX, nextY);
    requestRedraw();
  }

  function onDocMove(event: MouseEvent): void {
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
      setSymmetryAxis(getPartId(), snap.x2, snap.y2);
    }
    applyCursor();
    requestRedraw();
  }

  function onDocMouseUp(): void {
    stopDrag(false);
  }

  function onDocMouseDown(event: MouseEvent): void {
    if (!dragHit || event.button === 0) return;
    event.preventDefault();
    event.stopPropagation();
    stopDrag(true);
  }

  function onDocContextMenu(event: MouseEvent): void {
    if (!dragHit) return;
    event.preventDefault();
    stopDrag(true);
  }

  function onDocKeyDown(event: KeyboardEvent): void {
    if (!dragHit || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    stopDrag(true);
  }

  function onWindowBlur(): void {
    stopDrag(false);
  }

  function onDblClick(event: MouseEvent): void {
    if (isBusy() || event.altKey || event.shiftKey) return;
    const hit = hitTestEvent(event);
    if (!hit) return;
    event.preventDefault();
    const st = sessionStore.getState();
    if (hit === "xy") {
      resetSymmetryAxis(getPartId());
    } else if (hit === "x") {
      setSymmetryAxis(getPartId(), null, st.symmetryAxisY2);
    } else {
      setSymmetryAxis(getPartId(), st.symmetryAxisX2, null);
    }
    requestRedraw();
  }

  function onStageLeave(): void {
    const changed = hoverPixel !== null || hoverHit !== null;
    hoverPixel = null;
    hoverHit = null;
    if (!dragHit && !isBusy()) applyCursor();
    if (changed) requestRedraw();
  }

  stageEl.addEventListener("dblclick", onDblClick);
  stageEl.addEventListener("mouseleave", onStageLeave);
  document.addEventListener("mousemove", onDocMove);
  document.addEventListener("mouseup", onDocMouseUp);
  document.addEventListener("mousedown", onDocMouseDown, true);
  document.addEventListener("contextmenu", onDocContextMenu, true);
  document.addEventListener("keydown", onDocKeyDown, true);
  window.addEventListener("blur", onWindowBlur);

  function hasOpaquePixelInCircle(
    cx: number,
    cy: number,
    size: number,
    width: number,
    height: number,
  ): boolean {
    if (!sourceCtx) return true;
    const radius = Math.max(0.5, size / 2);
    const x0 = Math.max(0, Math.floor(cx - radius));
    const y0 = Math.max(0, Math.floor(cy - radius));
    const x1 = Math.min(width - 1, Math.ceil(cx + radius));
    const y1 = Math.min(height - 1, Math.ceil(cy + radius));
    if (x1 < x0 || y1 < y0) return false;
    const data = sourceCtx.getImageData(x0, y0, x1 - x0 + 1, y1 - y0 + 1).data;
    const r2 = radius * radius;
    const bw = x1 - x0 + 1;
    for (let y = y0; y <= y1; y++) {
      for (let x = x0; x <= x1; x++) {
        const dx = x - cx;
        const dy = y - cy;
        if (dx * dx + dy * dy > r2) continue;
        if (data[((y - y0) * bw + (x - x0)) * 4 + 3] > 0) return true;
      }
    }
    return false;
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
      // 落笔、Alt 吸色、Shift 平移或锁轴期间禁止抓取轴线，避免误中断绘画。
      if (event.button !== 0 || event.altKey || event.shiftKey || isBusy()) return false;
      const hit = hitTestEvent(event);
      if (!hit) return false;
      event.preventDefault();
      const st = sessionStore.getState();
      dragStartAxis = { x2: st.symmetryAxisX2, y2: st.symmetryAxisY2 };
      dragHit = hit;
      hoverHit = hit;
      applyCursor();
      updateAxisFromEvent(event);
      return true;
    },

    handleStageMove(event: MouseEvent, cx: number, cy: number): void {
      if (dragHit) return;
      const { width, height } = getDimensions();
      const inBounds = cx >= 0 && cy >= 0 && cx < width && cy < height;
      const nextPx = inBounds ? { cx, cy } : null;
      const pxChanged =
        hoverPixel?.cx !== nextPx?.cx || hoverPixel?.cy !== nextPx?.cy;
      hoverPixel = nextPx;

      const nextHit = isBusy() || event.altKey || event.shiftKey ? null : hitTestEvent(event);
      const hitChanged = nextHit !== hoverHit;
      hoverHit = nextHit;
      if (hitChanged && !isBusy()) applyCursor();

      const activeSym = sessionStore.getState().symmetryMode !== "none";
      if (hitChanged || (pxChanged && activeSym)) {
        requestRedraw();
      }
    },

    setGradientPreview(x0: number, y0: number, x1: number, y1: number): void {
      if (
        gradientVec &&
        gradientVec.x0 === x0 &&
        gradientVec.y0 === y0 &&
        gradientVec.x1 === x1 &&
        gradientVec.y1 === y1
      ) {
        return;
      }
      gradientVec = { x0, y0, x1, y1 };
      requestRedraw();
    },

    clearGradientPreview(): void {
      if (!gradientVec) return;
      gradientVec = null;
      requestRedraw();
    },

    syncCursor(): void {
      const st = sessionStore.getState();
      if (st.symmetryLocked || st.symmetryMode === "none") {
        hoverHit = null;
        dragHit = null;
        dragStartAxis = null;
      }
      if (!isBusy()) applyCursor();
      if (hoverPixel && st.symmetryMode !== "none") requestRedraw();
    },

    needsOverlay(): boolean {
      const { width, height } = getDimensions();
      if (width <= 0 || height <= 0) return false;
      return sessionStore.getState().symmetryMode !== "none" || gradientVec !== null;
    },

    drawOverlay(
      ctx: CanvasRenderingContext2D,
      bufW: number,
      bufH: number,
      unitScale: number,
    ): void {
      const { width, height } = getDimensions();
      if (width <= 0 || height <= 0) return;
      const scaleX = bufW / width;
      const scaleY = bufH / height;
      const axisState = readAxisState();
      const spec = getMainSymmetrySpec(width, height);

      if (axisState.mode !== "none") {
        drawSymmetryOverlay(ctx, {
          width,
          height,
          originX: 0,
          originY: 0,
          scaleX,
          scaleY,
          unitScale,
          spec: axisState,
          hoverHit,
          dragHit,
        });
      }

      if (gradientVec) {
        drawSymmetryGradientPreview(ctx, {
          width,
          height,
          originX: 0,
          originY: 0,
          scaleX,
          scaleY,
          unitScale,
          x0: gradientVec.x0,
          y0: gradientVec.y0,
          x1: gradientVec.x1,
          y1: gradientVec.y1,
          spec,
        });
        return;
      }

      if (!spec || !hoverPixel || dragHit || hoverHit) return;
      const { activeTool, brushSize, eraserMode } = sessionStore.getState();
      if (activeTool === "pan" || activeTool === "crop" || activeTool === "gradient") return;
      const kind =
        activeTool === "fill"
          ? "point"
          : activeTool === "softBrush" ||
              activeTool === "zoneBrush" ||
              (activeTool === "eraser" && eraserMode === "zone")
            ? "circle"
            : "rect";
      drawSymmetryBrushGhosts(ctx, {
        width,
        height,
        originX: 0,
        originY: 0,
        scaleX,
        scaleY,
        unitScale,
        cx: hoverPixel.cx,
        cy: hoverPixel.cy,
        size: brushSize,
        kind,
        spec,
        includePrimary: false,
        shouldDrawCircle:
          activeTool === "zoneBrush"
            ? (sx, sy, sz) => hasOpaquePixelInCircle(sx, sy, sz, width, height)
            : undefined,
      });
    },

    destroy(): void {
      stageEl.removeEventListener("dblclick", onDblClick);
      stageEl.removeEventListener("mouseleave", onStageLeave);
      document.removeEventListener("mousemove", onDocMove);
      document.removeEventListener("mouseup", onDocMouseUp);
      document.removeEventListener("mousedown", onDocMouseDown, true);
      document.removeEventListener("contextmenu", onDocContextMenu, true);
      document.removeEventListener("keydown", onDocKeyDown, true);
      window.removeEventListener("blur", onWindowBlur);
    },
  };
}
