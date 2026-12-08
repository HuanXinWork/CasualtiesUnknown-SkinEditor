// 编辑画布 DOM 骨架、几何连线插值、反色边框与底栏拖拽辅助函数。

import {
  createOrientationPart,
  createSidePart,
  listParts,
  type ApiError,
} from "../apiClient";
import { bumpPartListVersion, parsePartId } from "../stateStore";
import type { PartCategory } from "../stateStore/types";
import { t } from "../i18n";
import { CANVAS_CURSORS } from "../toolPanel/toolIcons";
import { getSize, setSize } from "../layoutEngine";
import { showToast } from "../toast";

const SIDE_SPLIT_SUFFIXES = [
  "uptorso",
  "downtorso",
  "head",
  "headback",
  "uparm",
  "downarm",
  "hand",
  "mildownarm",
  "milkytorso",
  "thigh",
  "crus",
  "foot",
  "tail",
] as const;

const DUNE_ALT_BARE_PARTS = new Set(["duneuparm", "dunedownarm", "dunehand", "dunethigh"]);

export function isSideSplittablePartName(partName: string): boolean {
  if (partName.endsWith("F") || partName.endsWith("B")) return false;
  const lower = partName.toLowerCase();
  // 与后端 `partManage::isSideSplittablePartName` 一致：拦截 `*Alt` 及 `handf`/`handb` 避免双重后缀。
  if (lower.endsWith("alt") || lower.endsWith("handf") || lower.endsWith("handb")) return false;
  return SIDE_SPLIT_SUFFIXES.some((s) => lower.endsWith(s));
}

/** 计算拆分前/后侧后的目标部件名，与后端 `partManage::sidePartFileName` 保持一致（Dune 四肢后侧用 `*Alt`）。 */
export function sidePartTargetName(partName: string, side: "F" | "B"): string {
  if (side === "B") {
    const bare = partName.startsWith("R_") ? partName.slice(2) : partName;
    if (DUNE_ALT_BARE_PARTS.has(bare.toLowerCase())) {
      return `${partName}Alt`;
    }
  }
  return `${partName}${side}`;
}

export function isOrientationSplittablePartName(
  partName: string,
  category: PartCategory,
): boolean {
  if (!partName || partName.startsWith("R_")) return false;
  return category === "Body" || category === "Head" || category === "Accessories";
}

export function bresenhamLine(
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): Array<[number, number]> {
  const pts: Array<[number, number]> = [];
  let cx = x0;
  let cy = y0;
  const dx = Math.abs(x1 - x0);
  const dy = Math.abs(y1 - y0);
  const sx = x0 < x1 ? 1 : -1;
  const sy = y0 < y1 ? 1 : -1;
  let err = dx - dy;
  for (;;) {
    pts.push([cx, cy]);
    if (cx === x1 && cy === y1) break;
    const e2 = err * 2;
    if (e2 > -dy) {
      err -= dy;
      cx += sx;
    }
    if (e2 < dx) {
      err += dx;
      cy += sy;
    }
  }
  return pts;
}

export function cursorForTool(tool: string, panning: boolean): string {
  if (panning) return "grabbing";
  if (tool === "pan") return "grab";
  if (tool === "crop") return "default";
  if (tool === "brush") return CANVAS_CURSORS.brush;
  if (tool === "softBrush") return CANVAS_CURSORS.softBrush;
  if (tool === "eraser") return CANVAS_CURSORS.eraser;
  if (tool === "gradient") return CANVAS_CURSORS.gradient;
  if (tool === "fill") return CANVAS_CURSORS.fill;
  if (tool === "zoneBrush") return CANVAS_CURSORS.zoneBrush;
  return "crosshair";
}

const MAX_DISPLAY_DIM = 4096;

/**
 * 将 1:1 离屏源画布按当前 CSS 显示尺寸与 DPR 硬边缘重绘到目标画布。
 * 通过直接放大显示画布 backing store 并关闭平滑，避免父容器 CSS scale() 在 WebView2 GPU 合成层引发双线性渗色。
 */
export function blitPixelCanvas(
  source: HTMLCanvasElement,
  target: HTMLCanvasElement,
  targetCtx: CanvasRenderingContext2D | null,
  cssW: number,
  cssH: number,
  maxDim = MAX_DISPLAY_DIM,
): void {
  if (!targetCtx || source.width <= 0 || source.height <= 0 || cssW <= 0 || cssH <= 0) return;
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const rawW = cssW * dpr;
  const rawH = cssH * dpr;
  const clamp = Math.min(1, maxDim / Math.max(rawW, rawH));
  const bufW = Math.max(1, Math.round(rawW * clamp));
  const bufH = Math.max(1, Math.round(rawH * clamp));
  if (target.width !== bufW || target.height !== bufH) {
    target.width = bufW;
    target.height = bufH;
  }
  targetCtx.imageSmoothingEnabled = false;
  targetCtx.clearRect(0, 0, bufW, bufH);
  targetCtx.drawImage(source, 0, 0, bufW, bufH);
}

export function buildEditorCanvasHtml(): string {
  return (
    `<div class="editor-canvas-toolbar" style="display:flex;align-items:center;gap:8px;padding:8px;border-bottom:1px solid rgba(var(--border-rgb),var(--border-opacity));">` +
    `<button class="btn" data-role="zoom-out">-</button>` +
    `<span class="mono" data-role="zoom-pct">100%</span>` +
    `<button class="btn" data-role="zoom-in">+</button>` +
    `<span class="mono" data-role="meta" style="margin-left:8px;opacity:0.7;"></span>` +
    `</div>` +
    `<div class="crop-action-bar" data-role="crop-bar" hidden></div>` +
    `<div class="editor-canvas-stage" style="flex:1;min-height:0;overflow:auto;display:flex;align-items:center;justify-content:center;padding:16px;">` +
    `<div class="transparent-grid" data-role="grid" style="display:none;position:relative;flex:none;"><canvas style="display:block;width:100%;height:100%;image-rendering:pixelated;"></canvas><canvas data-role="zones-overlay" style="position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none;image-rendering:pixelated;"></canvas><canvas data-role="canvas-overlay" data-skip-pick="true" style="position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none;"></canvas></div>` +
    `<div data-role="placeholder" style="opacity:0.6;">${t("editorCanvas.notSelected")}</div>` +
    `</div>` +
    `<div class="editor-canvas-footer-grip" data-role="footer-grip" style="flex:none;height:6px;cursor:row-resize;background:transparent;position:relative;"><div style="position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);width:32px;height:2px;border-radius:2px;background:rgba(var(--border-rgb),0.25);pointer-events:none;"></div></div>` +
    `<div class="editor-canvas-footer" data-role="footer" style="flex:none;display:flex;flex-direction:column;gap:6px;padding:8px;border-top:1px solid rgba(var(--border-rgb),var(--border-opacity));overflow:auto;">` +
    `<div data-role="footer-row1" style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">` +
    `<button class="btn" data-role="resize-btn" disabled></button>` +
    `<label data-role="acc-toggle-wrap" style="display:none;align-items:center;gap:6px;cursor:pointer;user-select:none;">` +
    `<span data-role="acc-toggle-text" style="font-size:13px;"></span>` +
    `<span data-role="acc-toggle-track" style="position:relative;display:inline-block;width:36px;height:18px;background:#999;border-radius:9px;transition:background 0.15s;">` +
    `<span data-role="acc-toggle-knob" style="position:absolute;top:2px;left:2px;width:14px;height:14px;background:#fff;border-radius:50%;transition:left 0.15s;"></span>` +
    `</span>` +
    `</label>` +
    `<button class="btn" data-role="acc-advanced-btn" style="display:none;"></button>` +
    `<button class="btn" data-role="side-f-btn" style="display:none;"></button>` +
    `<button class="btn" data-role="side-b-btn" style="display:none;"></button>` +
    `<button class="btn" data-role="orient-r-btn" style="display:none;"></button>` +
    `<button class="btn" data-role="transform-toggle"></button>` +
    `</div>` +
    `<div data-role="transform-panel" style="display:none;padding:6px 8px;background:rgba(var(--border-rgb),0.05);border-radius:4px;"></div>` +
    `<div data-role="acc-advanced-panel" style="display:none;flex-direction:column;gap:6px;padding:6px 8px;background:rgba(var(--border-rgb),0.05);border-radius:4px;">` +
    `<div style="display:flex;flex-wrap:wrap;gap:6px 12px;align-items:center;font-size:12px;">` +
    `<label style="display:flex;align-items:center;gap:4px;"><span data-role="acc-adv-offX-label"></span><input class="input" type="number" data-role="acc-adv-offX" style="width:56px;" /></label>` +
    `<label style="display:flex;align-items:center;gap:4px;"><span data-role="acc-adv-offY-label"></span><input class="input" type="number" data-role="acc-adv-offY" style="width:56px;" /></label>` +
    `<label style="display:flex;align-items:center;gap:4px;"><span data-role="acc-adv-rot-label"></span><input class="input" type="number" data-role="acc-adv-rot" step="1" style="width:60px;" /></label>` +
    `<label style="display:flex;align-items:center;gap:4px;"><span data-role="acc-adv-z-label"></span><input class="input" type="number" data-role="acc-adv-z" style="width:56px;" /></label>` +
    `<label style="display:flex;align-items:center;gap:4px;"><span data-role="acc-adv-slot-label"></span><span data-role="acc-adv-slot-host"></span></label>` +
    `<span data-role="acc-adv-status" style="font-size:11px;opacity:0.65;"></span>` +
    `</div>` +
    `</div>` +
    `</div>` +
    `<div class="editor-status-bar" data-role="status-bar"></div>`
  );
}

export function attachInvertedBorder(target: HTMLElement): () => void {
  function parseHex(hex: string): [number, number, number] | null {
    const v = hex.trim().replace(/^#/, "");
    if (v.length === 3) {
      const r = parseInt(v[0] + v[0], 16);
      const g = parseInt(v[1] + v[1], 16);
      const b = parseInt(v[2] + v[2], 16);
      return Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b) ? null : [r, g, b];
    }
    if (v.length === 6) {
      const r = parseInt(v.slice(0, 2), 16);
      const g = parseInt(v.slice(2, 4), 16);
      const b = parseInt(v.slice(4, 6), 16);
      return Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b) ? null : [r, g, b];
    }
    return null;
  }
  function refresh(): void {
    const raw = getComputedStyle(document.documentElement).getPropertyValue("--background");
    const rgb = parseHex(raw) ?? [255, 255, 255];
    let inv: [number, number, number] = [255 - rgb[0], 255 - rgb[1], 255 - rgb[2]];
    if (
      Math.abs(rgb[0] - 128) <= 8 &&
      Math.abs(rgb[1] - 128) <= 8 &&
      Math.abs(rgb[2] - 128) <= 8
    ) {
      inv = [255, 255, 255];
    }
    target.style.outline = `4px solid rgb(${inv[0]},${inv[1]},${inv[2]})`;
    target.style.outlineOffset = "2px";
  }
  refresh();
  window.addEventListener("themeApplied", refresh);
  return () => window.removeEventListener("themeApplied", refresh);
}

export function attachFooterGrip(
  container: HTMLElement,
  footerEl: HTMLElement,
  footerGripEl: HTMLElement,
): void {
  const clampPct = (n: number): number => Math.max(10, Math.min(70, n));
  let footerPct = clampPct(getSize("editorCanvas.footerPct") ?? 25);
  const applyFooterHeight = (): void => {
    footerEl.style.flex = `0 0 ${footerPct}%`;
  };
  applyFooterHeight();
  footerGripEl.addEventListener("mousedown", (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const containerRect = container.getBoundingClientRect();
    if (containerRect.height <= 0) return;
    const startY = event.clientY;
    const startPct = footerPct;
    const prevCursor = document.body.style.cursor;
    const prevSelect = document.body.style.userSelect;
    document.body.style.cursor = "row-resize";
    document.body.style.userSelect = "none";
    function onMove(ev: MouseEvent): void {
      const dy = ev.clientY - startY;
      footerPct = clampPct(startPct - (dy / containerRect.height) * 100);
      applyFooterHeight();
    }
    function onUp(): void {
      document.body.style.cursor = prevCursor;
      document.body.style.userSelect = prevSelect;
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseup", onUp);
      setSize("editorCanvas.footerPct", footerPct);
    }
    document.addEventListener("mousemove", onMove);
    document.addEventListener("mouseup", onUp);
  });
}

export interface MirrorPartControls {
  refresh(partId: string | null, partName: string | null): void;
  clear(): void;
  applyTexts(): void;
}

/** 管理前后侧 (F/B) 与朝右 (R_) 衍生部件创建按钮的显隐探测与触发逻辑。 */
export function mountMirrorPartControls(
  skinRoot: string,
  sideFBtn: HTMLButtonElement,
  sideBBtn: HTMLButtonElement,
  orientRBtn: HTMLButtonElement,
): MirrorPartControls {
  let activePartId: string | null = null;
  let sideF = false;
  let sideB = false;
  let orientR = false;
  let querySeq = 0;

  function syncVisibility(): void {
    sideFBtn.textContent = t("editorCanvas.createSideFBtn");
    sideBBtn.textContent = t("editorCanvas.createSideBBtn");
    orientRBtn.textContent = t("editorCanvas.createOrientRBtn");
    sideFBtn.style.display = activePartId && sideF ? "" : "none";
    sideBBtn.style.display = activePartId && sideB ? "" : "none";
    orientRBtn.style.display = activePartId && orientR ? "" : "none";
  }

  function attachSide(btn: HTMLButtonElement, side: "F" | "B", isAvail: () => boolean): void {
    btn.addEventListener("click", () => {
      if (!activePartId || !isAvail()) return;
      const parsed = parsePartId(activePartId);
      if (!parsed) return;
      btn.disabled = true;
      createSidePart(skinRoot, parsed.skinName, parsed.category, parsed.partName, side)
        .then((r) => {
          showToast(`✓ ${r.sidePartName}`, "info");
          if (side === "F") sideF = false;
          else sideB = false;
          syncVisibility();
          bumpPartListVersion();
        })
        .catch((e: ApiError) => showToast(e?.message ?? String(e), "error"))
        .finally(() => {
          btn.disabled = false;
        });
    });
  }
  attachSide(sideFBtn, "F", () => sideF);
  attachSide(sideBBtn, "B", () => sideB);

  orientRBtn.addEventListener("click", () => {
    if (!activePartId || !orientR) return;
    const parsed = parsePartId(activePartId);
    if (!parsed) return;
    orientRBtn.disabled = true;
    createOrientationPart(skinRoot, parsed.skinName, parsed.category, parsed.partName)
      .then((r) => {
        showToast(`✓ ${r.orientationPartName}`, "info");
        orientR = false;
        syncVisibility();
        bumpPartListVersion();
      })
      .catch((e: ApiError) => showToast(e?.message ?? String(e), "error"))
      .finally(() => {
        orientRBtn.disabled = false;
      });
  });

  return {
    refresh(partId: string | null, partName: string | null): void {
      activePartId = partId;
      sideF = false;
      sideB = false;
      orientR = false;
      const parsed = partId ? parsePartId(partId) : null;
      if (!partId || !partName || !parsed) {
        syncVisibility();
        return;
      }
      const sideEligible =
        (parsed.category === "Body" || parsed.category === "Head") &&
        isSideSplittablePartName(partName);
      const orientEligible = isOrientationSplittablePartName(partName, parsed.category);
      if (!sideEligible && !orientEligible) {
        syncVisibility();
        return;
      }
      const seq = ++querySeq;
      listParts(skinRoot, parsed.skinName)
        .then((skin) => {
          if (seq !== querySeq || activePartId !== partId) return;
          const list =
            parsed.category === "Body"
              ? skin.body
              : parsed.category === "Head"
                ? skin.head
                : parsed.category === "Wings"
                  ? skin.wings
                  : parsed.category === "Blood"
                    ? skin.blood
                    : skin.accessories;
          const lowerNames = new Set(list.map((p) => p.name.toLowerCase()));
          if (sideEligible) {
            const targetF = sidePartTargetName(partName, "F").toLowerCase();
            const targetB = sidePartTargetName(partName, "B").toLowerCase();
            // B 侧同时检查 `*Alt` 与 `*B`（大小写无关），防止新拆变体与既有旧后缀互抢。
            sideF = !lowerNames.has(targetF);
            sideB =
              !lowerNames.has(targetB) &&
              !lowerNames.has(`${partName}B`.toLowerCase()) &&
              !lowerNames.has(`${partName}Alt`.toLowerCase());
          }
          if (orientEligible) {
            orientR = !lowerNames.has(`r_${partName.toLowerCase()}`);
          }
          syncVisibility();
        })
        .catch(() => {
          if (seq === querySeq) syncVisibility();
        });
    },
    clear(): void {
      activePartId = null;
      sideF = false;
      sideB = false;
      orientR = false;
      syncVisibility();
    },
    applyTexts(): void {
      syncVisibility();
    },
  };
}
