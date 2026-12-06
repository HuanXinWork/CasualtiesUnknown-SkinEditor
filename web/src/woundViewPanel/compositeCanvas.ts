// 中央医疗面板 T-Pose 全身组合直绘画布（高 DPI 硬边缘像素绘制、单飞合批笔触队列与 surface 注册）。

import {
  woundCompositeBeginStroke, woundCompositeDiscard, woundCompositeEndStroke,
  woundCompositeGenerateOutline, woundCompositePaint, woundCompositeRedo,
  woundCompositeSave, woundCompositeUndo,
  type ApiError, type WoundCompositeChannel, type WoundCompositePoint,
  type WoundCompositeResponse, type WoundCompositeTool,
} from "../apiClient";
import {
  bumpPartListVersion, bumpWoundViewVersion, getWoundSymmetrySpec, normalizeSoftBrushHardness,
  registerPaintSurface, sessionStore,
} from "../stateStore";
import { createCompositeSymmetryController } from "./compositeSymmetry";
import { cursorForTool } from "../editorCanvas/canvasHelpers";
import { subscribeLang, t } from "../i18n";
import { showToast } from "../toast";
import {
  applyEndStroke, applyResponse, composeEditImageData, fmtWoundText, getWoundState,
  hitTestWoundComposite, loadComposite, markCompositeSaved, setWoundUiState,
  slotTopLeft, subscribeWoundState, type WoundHitInfo,
} from "./sharedCache";

const CHANNELS: readonly WoundCompositeChannel[] = ["middle", "outline", "disfigured", "eyegone"];
const ZOOM_MIN = 1;
const ZOOM_MAX = 8;

const TEMPLATE_HTML =
  `<div style="flex:none;display:flex;align-items:center;gap:6px;flex-wrap:wrap;padding:5px 8px;border-bottom:1px solid rgba(var(--border-rgb),var(--border-opacity));font-size:12px;">` +
  `<div style="display:inline-flex;align-items:center;gap:3px;">${CHANNELS.map((c) => `<button type="button" class="btn" data-channel="${c}" style="padding:3px 7px;font-size:11px;"></button>`).join("")}</div>` +
  `<span class="toolbar-sep"></span>` +
  `<label data-role="mirror-wrap" style="display:inline-flex;align-items:center;gap:4px;cursor:pointer;user-select:none;"><input type="checkbox" data-role="mirror"><span data-role="mirror-txt"></span></label>` +
  `<span class="toolbar-sep"></span>` +
  `<span data-role="sym-host" style="display:inline-flex;align-items:center;"></span>` +
  `<span class="toolbar-sep"></span>` +
  `<label style="display:inline-flex;align-items:center;gap:4px;cursor:pointer;user-select:none;"><input type="checkbox" data-role="boxes"><span data-role="boxes-txt"></span></label>` +
  `<span class="toolbar-sep"></span>` +
  `<button type="button" class="btn" data-role="gen-out" style="padding:3px 8px;font-size:11px;"></button>` +
  `<button type="button" class="btn" data-role="fit" style="padding:3px 8px;font-size:11px;margin-left:auto;"></button></div>` +
  `<div data-role="stage" style="flex:1;min-height:0;position:relative;overflow:hidden;background:var(--background);user-select:none;">` +
  `<canvas data-role="display" style="display:block;width:100%;height:100%;"></canvas>` +
  `<div data-role="placeholder" style="position:absolute;inset:0;display:none;align-items:center;justify-content:center;padding:16px;text-align:center;opacity:0.72;pointer-events:none;font-size:13px;"></div></div>` +
  `<div class="editor-status-bar" style="overflow:hidden;">` +
  `<span class="editor-status-item mono" data-role="coord" style="flex:none;"></span>` +
  `<span class="editor-status-item mono" data-role="hit" style="flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;"></span>` +
  `<span class="editor-status-item" data-role="dirty" style="flex:none;"></span>` +
  `<span class="editor-status-item mono" data-role="zoom" style="flex:none;"></span></div>`;

const clampZoom = (z: number): number => Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, Math.round(z * 4) / 4));
const resolvePaintTool = (tool: string): WoundCompositeTool =>
  tool === "eraser" || tool === "softBrush" || tool === "fill" ? tool : "brush";

function makeCheckerPattern(ctx: CanvasRenderingContext2D, dpr: number): CanvasPattern | null {
  const cs = getComputedStyle(document.documentElement), step = Math.max(4, Math.round(8 * dpr));
  const tile = document.createElement("canvas");
  tile.width = step * 2; tile.height = step * 2;
  const tc = tile.getContext("2d");
  if (!tc) return null;
  tc.fillStyle = cs.getPropertyValue("--checker-light").trim() || "#ffffff"; tc.fillRect(0, 0, step * 2, step * 2);
  tc.fillStyle = cs.getPropertyValue("--checker-dark").trim() || "#e5e5e5"; tc.fillRect(0, 0, step, step); tc.fillRect(step, step, step, step);
  return ctx.createPattern(tile, "repeat");
}

export function mountWoundCompositeCanvas(container: HTMLElement, skinRoot: string): () => void {
  const root = document.createElement("div");
  root.className = "wound-composite-root";
  root.style.cssText = "display:none;flex:1;min-height:0;width:100%;height:100%;flex-direction:column;overflow:hidden;";
  root.innerHTML = TEMPLATE_HTML;
  container.appendChild(root);

  const q = <T extends HTMLElement>(role: string): T => root.querySelector<T>(`[data-role="${role}"]`)!;
  const channelBtns = new Map(CHANNELS.map((ch) => {
    const btn = root.querySelector<HTMLButtonElement>(`[data-channel="${ch}"]`)!;
    btn.addEventListener("click", () => setWoundUiState({ channel: ch }));
    return [ch, btn] as const;
  }));
  const mirrorWrap = q<HTMLLabelElement>("mirror-wrap");
  const mirrorCb = q<HTMLInputElement>("mirror"), mirrorTxt = q<HTMLSpanElement>("mirror-txt");
  const symHost = q<HTMLSpanElement>("sym-host");
  const boxesCb = q<HTMLInputElement>("boxes"), boxesTxt = q<HTMLSpanElement>("boxes-txt");
  const genOutBtn = q<HTMLButtonElement>("gen-out"), fitBtn = q<HTMLButtonElement>("fit");
  const stageEl = q<HTMLDivElement>("stage"), displayCanvas = q<HTMLCanvasElement>("display");
  const placeholderEl = q<HTMLDivElement>("placeholder");
  const coordEl = q<HTMLSpanElement>("coord"), hitEl = q<HTMLSpanElement>("hit");
  const dirtyEl = q<HTMLSpanElement>("dirty"), zoomEl = q<HTMLSpanElement>("zoom");
  const ctx = displayCanvas.getContext("2d");

  // 离屏 1:1 逻辑画布缓存合成结果，避免平移/缩放/悬停重绘时重复跑像素混合。
  const sourceCanvas = document.createElement("canvas");
  const sourceCtx = sourceCanvas.getContext("2d");

  let zoom = 2, panX = 0, panY = 0, stageW = 0, stageH = 0;
  let hasAutoFit = false, wasActive = false, spaceDown = false, altDown = false, isPanning = false;
  let panStartX = 0, panStartY = 0, panOrigX = 0, panOrigY = 0;
  let hoverPos: { x: number; y: number } | null = null, hoverHit: WoundHitInfo | null = null;
  let isPainting = false, inFlightPaints = 0;
  let paintingTool: WoundCompositeTool = "brush";
  let pendingPoints: WoundCompositePoint[] = [];
  let lastQueuedPt: WoundCompositePoint | null = null, lastSentPt: WoundCompositePoint | null = null;
  let strokeQueue: Promise<void> = Promise.resolve();
  let lastLoadSig = "", rafId = 0;

  const enqueue = (op: () => Promise<void>): Promise<void> => (strokeQueue = strokeQueue.then(op, op));
  const currentLoadSig = (): string => {
    const s = sessionStore.getState();
    return `${s.currentSkinName ?? ""}::${s.woundSpecies}::${s.woundViewVersion}`;
  };

  function rebuildSourceCanvas(): void {
    const s = getWoundState();
    if (!s.loaded) return;
    const img = composeEditImageData(s);
    if (sourceCanvas.width !== img.width || sourceCanvas.height !== img.height) {
      sourceCanvas.width = img.width; sourceCanvas.height = img.height;
    }
    sourceCtx?.putImageData(img, 0, 0);
  }

  function layoutOrigin(): { ox: number; oy: number; dw: number; dh: number } {
    const s = getWoundState();
    const dw = (s.canvasWidth || 264) * zoom, dh = (s.canvasHeight || 248) * zoom;
    return { ox: Math.floor((stageW - dw) * 0.5 + panX), oy: Math.floor((stageH - dh) * 0.5 + panY), dw, dh };
  }

  function clientToLogical(clientX: number, clientY: number): { x: number; y: number } {
    const rect = displayCanvas.getBoundingClientRect();
    const { ox, oy } = layoutOrigin();
    return { x: Math.floor((clientX - rect.left - ox) / zoom), y: Math.floor((clientY - rect.top - oy) / zoom) };
  }

  function fitView(): void {
    const s = getWoundState();
    if (stageW <= 20 || stageH <= 20) return;
    zoom = clampZoom(Math.max(ZOOM_MIN, Math.min((stageW - 32) / (s.canvasWidth || 264), (stageH - 32) / (s.canvasHeight || 248))));
    panX = 0; panY = 0; hasAutoFit = true;
    scheduleDraw(); updateStatusBar();
  }

  const symCtrl = createCompositeSymmetryController({
    toolbarHost: symHost,
    displayCanvas,
    getLayout: () => {
      const s = getWoundState();
      const o = layoutOrigin();
      return { ...o, zoom, width: s.canvasWidth || 264, height: s.canvasHeight || 248 };
    },
    isLoaded: () => getWoundState().loaded,
    isBusy: () => isPainting || isPanning || spaceDown,
    onUpdateCursor: () => updateCursor(),
    onScheduleDraw: () => scheduleDraw(),
  });

  function updateCursor(): void {
    const tool = sessionStore.getState().activeTool as string;
    const eyedrop = altDown || tool === "eyedropper";
    stageEl.classList.toggle("canvas-eyedrop", eyedrop);
    const symCursor = eyedrop || isPanning || spaceDown ? null : symCtrl.getCursorOverride();
    displayCanvas.style.cursor = eyedrop ? "" : isPanning ? "grabbing" : spaceDown ? "grab" : symCursor ?? cursorForTool(tool, false);
  }

  function updateStatusBar(): void {
    const s = getWoundState();
    const inBounds = hoverPos && hoverPos.x >= 0 && hoverPos.y >= 0 && hoverPos.x < s.canvasWidth && hoverPos.y < s.canvasHeight;
    coordEl.textContent = `${t("woundView.status.coord")}: ${inBounds ? `(${hoverPos!.x}, ${hoverPos!.y})` : "—"}`;
    hitEl.textContent = `${t("woundView.status.hit")}: ${hoverHit ? `${hoverHit.key}.png (${hoverHit.lx}, ${hoverHit.ly})` : "—"}`;
    dirtyEl.textContent = `${t("woundView.status.dirty")}: ${s.dirtyFiles.length}`;
    dirtyEl.style.color = s.dirtyFiles.length > 0 ? "var(--warn-color)" : "";
    zoomEl.textContent = `${t("woundView.status.zoom")}: ${zoom.toFixed(zoom % 1 === 0 ? 0 : 2)}×`;
  }

  function drawOverlayGuides(c: CanvasRenderingContext2D, ox: number, oy: number, dpr: number): void {
    const s = getWoundState();
    const cw = s.canvasWidth || 264, ch = s.canvasHeight || 248;

    if (zoom >= 4) {
      c.save(); c.strokeStyle = "rgba(128,128,128,0.22)"; c.lineWidth = 1; c.beginPath();
      for (let x = 1; x < cw; x++) { const px = Math.round((ox + x * zoom) * dpr) + 0.5; c.moveTo(px, oy * dpr); c.lineTo(px, (oy + ch * zoom) * dpr); }
      for (let y = 1; y < ch; y++) { const py = Math.round((oy + y * zoom) * dpr) + 0.5; c.moveTo(ox * dpr, py); c.lineTo((ox + cw * zoom) * dpr, py); }
      c.stroke(); c.restore();
    }

    if (s.showBoxes) {
      c.save();
      const midX = Math.round((ox + s.centerX * zoom) * dpr) + 0.5;
      c.strokeStyle = "rgba(37, 99, 235, 0.35)"; c.lineWidth = Math.max(1, dpr); c.setLineDash([4 * dpr, 4 * dpr]);
      c.beginPath(); c.moveTo(midX, oy * dpr); c.lineTo(midX, (oy + ch * zoom) * dpr); c.stroke();
      for (const part of s.parts) {
        const isLocked = s.lockedPart === part.id, isHover = hoverHit?.partId === part.id;
        for (const scx of part.paired ? [part.cx, -part.cx] : [part.cx]) {
          const [rx, ry] = slotTopLeft(scx, part.cy, part.width, part.height, s.centerX, s.centerY);
          c.setLineDash(part.expanded ? [5 * dpr, 3 * dpr] : []);
          c.strokeStyle = isLocked ? "#2563eb" : isHover ? "#d97706" : part.expanded ? "rgba(14,165,233,0.65)" : "rgba(128,128,128,0.42)";
          c.lineWidth = (isLocked ? 2 : isHover ? 1.6 : 1) * dpr;
          c.strokeRect((ox + rx * zoom) * dpr + 0.5, (oy + ry * zoom) * dpr + 0.5, Math.max(1, part.width * zoom * dpr - 1), Math.max(1, part.height * zoom * dpr - 1));
        }
      }
      c.restore();
    }

    const activeTool = sessionStore.getState().activeTool as string;
    const size = Math.max(1, Math.min(32, Math.round(sessionStore.getState().brushSize)));
    const canGhost = Boolean(hoverPos && !isPanning && !altDown && activeTool !== "pan" && activeTool !== "eyedropper");
    if (canGhost && activeTool !== "fill" && !symCtrl.getCursorOverride()) {
      c.save(); c.strokeStyle = "rgba(37, 99, 235, 0.8)"; c.lineWidth = Math.max(1, dpr);
      if (activeTool === "softBrush") {
        c.beginPath(); c.arc((ox + (hoverPos!.x + 0.5) * zoom) * dpr, (oy + (hoverPos!.y + 0.5) * zoom) * dpr, size * 0.5 * zoom * dpr, 0, Math.PI * 2); c.stroke();
      } else {
        const half = Math.floor(size / 2);
        c.strokeRect((ox + (hoverPos!.x - half) * zoom) * dpr + 0.5, (oy + (hoverPos!.y - half) * zoom) * dpr + 0.5, size * zoom * dpr, size * zoom * dpr);
      }
      c.restore();
    }
    symCtrl.drawOverlay(c, ox, oy, zoom, dpr, hoverPos, activeTool, size, canGhost);
  }

  function drawNow(): void {
    rafId = 0;
    if (!ctx || !sessionStore.getState().woundCompositeActive) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const bw = Math.max(1, Math.round(stageW * dpr)), bh = Math.max(1, Math.round(stageH * dpr));
    if (displayCanvas.width !== bw || displayCanvas.height !== bh) { displayCanvas.width = bw; displayCanvas.height = bh; }
    ctx.clearRect(0, 0, bw, bh);

    const s = getWoundState();
    if (!s.loaded || sourceCanvas.width <= 0) return;

    const { ox, oy, dw, dh } = layoutOrigin();
    const dx = Math.round(ox * dpr), dy = Math.round(oy * dpr), ddw = Math.round(dw * dpr), ddh = Math.round(dh * dpr);
    const pat = makeCheckerPattern(ctx, dpr);
    if (pat) { ctx.save(); ctx.translate(dx, dy); ctx.fillStyle = pat; ctx.fillRect(0, 0, ddw, ddh); ctx.restore(); }
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(sourceCanvas, dx, dy, ddw, ddh);
    ctx.strokeStyle = "rgba(128,128,128,0.45)"; ctx.lineWidth = Math.max(1, dpr);
    ctx.strokeRect(dx + 0.5, dy + 0.5, Math.max(1, ddw - 1), Math.max(1, ddh - 1));
    drawOverlayGuides(ctx, ox, oy, dpr);
  }

  const scheduleDraw = (): void => { if (!rafId) rafId = window.requestAnimationFrame(drawNow); };

  function pickColorAt(gx: number, gy: number): void {
    const hit = hitTestWoundComposite(getWoundState(), gx, gy);
    if (hit) {
      const off = (hit.ly * hit.buf.w + hit.lx) * 4;
      if (hit.buf.data[off + 3] > 0) {
        sessionStore.setState({ color: [hit.buf.data[off], hit.buf.data[off + 1], hit.buf.data[off + 2]] });
        return;
      }
    }
    if (!sourceCtx || gx < 0 || gy < 0 || gx >= sourceCanvas.width || gy >= sourceCanvas.height) return;
    const px = sourceCtx.getImageData(gx, gy, 1, 1).data;
    if (px[3] > 0) sessionStore.setState({ color: [px[0], px[1], px[2]] });
  }

  function sendPaint(tool: WoundCompositeTool, points: WoundCompositePoint[], onDone?: () => void): void {
    const s = getWoundState(), sess = sessionStore.getState();
    if (!s.skinName) { onDone?.(); return; }
    const params = {
      skinRoot, skinName: s.skinName, species: s.species || null, tool, channel: s.channel, points,
      color: [sess.color[0], sess.color[1], sess.color[2], sess.alpha] as [number, number, number, number],
      radius: tool === "fill" ? 1 : Math.max(1, Math.min(32, Math.round(sess.brushSize))),
      hardness: tool === "softBrush" ? normalizeSoftBrushHardness(sess.softBrushHardness) : null,
      lockedPart: s.lockedPart, mirror: s.mirror,
      symmetry: getWoundSymmetrySpec(s.canvasWidth || 264, s.canvasHeight || 248),
    };
    void enqueue(async () => {
      try { applyResponse(await woundCompositePaint(params)); }
      catch (err) { showToast((err as ApiError)?.message ?? String(err), "error"); }
      finally { onDone?.(); }
    });
  }

  function flushPaintPoints(forceTail = false): void {
    if ((!forceTail && inFlightPaints > 0) || pendingPoints.length === 0) return;
    const batch = lastSentPt ? [lastSentPt, ...pendingPoints] : [...pendingPoints];
    lastSentPt = pendingPoints[pendingPoints.length - 1];
    pendingPoints = [];
    inFlightPaints++;
    sendPaint(paintingTool, batch, () => {
      inFlightPaints = Math.max(0, inFlightPaints - 1);
      if (pendingPoints.length > 0) flushPaintPoints();
    });
  }

  function finishStroke(): void {
    if (!isPainting) return;
    isPainting = false;
    // 强制将尾批点（衔接 lastSentPt）在 endStroke 之前同步排入 FIFO 串行队列，避免断线与撤销拆步。
    flushPaintPoints(true);
    const { skinName, species } = getWoundState();
    lastQueuedPt = null; lastSentPt = null;
    if (!skinName) return;
    void enqueue(async () => {
      try { applyEndStroke(await woundCompositeEndStroke(skinRoot, skinName, species || null)); }
      catch (err) { console.warn("[woundComposite] endStroke failed", err); }
    });
  }

  displayCanvas.addEventListener("mousedown", (e) => {
    if (symCtrl.isDragging()) { e.preventDefault(); return; }
    const s = getWoundState();
    if (!s.loaded || !s.skinName) return;
    const tool = sessionStore.getState().activeTool as string;
    if (e.button === 1 || (e.button === 0 && (spaceDown || tool === "pan"))) {
      e.preventDefault(); isPanning = true; panStartX = e.clientX; panStartY = e.clientY; panOrigX = panX; panOrigY = panY;
      updateCursor(); return;
    }
    if (e.button !== 0) return;
    if (symCtrl.handleMouseDown(e)) return;
    e.preventDefault();
    const pt = clientToLogical(e.clientX, e.clientY);
    if (e.altKey || tool === "eyedropper") { pickColorAt(pt.x, pt.y); return; }

    const mapped = resolvePaintTool(tool);
    if (mapped === "fill") { sendPaint("fill", [pt]); return; }

    isPainting = true; paintingTool = mapped; pendingPoints = [pt]; lastQueuedPt = pt; lastSentPt = null;
    const targetSkin = s.skinName, targetSpecies = s.species || null;
    void enqueue(async () => {
      try { await woundCompositeBeginStroke(skinRoot, targetSkin, targetSpecies); }
      catch (err) { console.warn("[woundComposite] beginStroke failed", err); }
    });
    flushPaintPoints();
  });

  displayCanvas.addEventListener("mousemove", (e) => {
    hoverPos = clientToLogical(e.clientX, e.clientY);
    hoverHit = hitTestWoundComposite(getWoundState(), hoverPos.x, hoverPos.y);
    symCtrl.handleMouseMove(e);
    updateStatusBar(); scheduleDraw();
  });
  displayCanvas.addEventListener("mouseleave", () => { hoverPos = null; hoverHit = null; symCtrl.handleMouseLeave(); updateStatusBar(); scheduleDraw(); });
  displayCanvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    const rect = displayCanvas.getBoundingClientRect();
    const mx = e.clientX - rect.left, my = e.clientY - rect.top;
    const prev = layoutOrigin();
    const lx = (mx - prev.ox) / zoom, ly = (my - prev.oy) / zoom;
    const nextZoom = clampZoom(zoom * (e.deltaY < 0 ? 1.25 : 0.8));
    if (nextZoom === zoom) return;
    zoom = nextZoom;
    const s = getWoundState();
    panX = mx - lx * zoom - (stageW - (s.canvasWidth || 264) * zoom) * 0.5;
    panY = my - ly * zoom - (stageH - (s.canvasHeight || 248) * zoom) * 0.5;
    updateStatusBar(); scheduleDraw();
  }, { passive: false });

  const onWinMove = (e: MouseEvent): void => {
    if (isPanning) { panX = panOrigX + (e.clientX - panStartX); panY = panOrigY + (e.clientY - panStartY); scheduleDraw(); return; }
    if (!isPainting) return;
    const pt = clientToLogical(e.clientX, e.clientY);
    if (lastQueuedPt && lastQueuedPt.x === pt.x && lastQueuedPt.y === pt.y) return;
    lastQueuedPt = pt; pendingPoints.push(pt); flushPaintPoints();
  };
  const onWinUp = (): void => { if (isPanning) { isPanning = false; updateCursor(); } finishStroke(); };
  const onKey = (down: boolean) => (e: KeyboardEvent): void => {
    if (down && !sessionStore.getState().woundCompositeActive) return;
    if (e.key === "Alt") { altDown = down; updateCursor(); }
    if (e.code === "Space" && (!down || (!e.repeat && !(e.target instanceof HTMLInputElement) && !(e.target instanceof HTMLTextAreaElement)))) {
      spaceDown = down; updateCursor();
    }
  };
  const onKeyDown = onKey(true), onKeyUp = onKey(false);
  const onBlur = (): void => { altDown = false; spaceDown = false; onWinUp(); };

  mirrorCb.addEventListener("change", () => setWoundUiState({ mirror: mirrorCb.checked }));
  boxesCb.addEventListener("change", () => setWoundUiState({ showBoxes: boxesCb.checked }));
  fitBtn.addEventListener("click", fitView);
  genOutBtn.addEventListener("click", () => {
    const s = getWoundState();
    if (!s.skinName || !s.loaded) return;
    genOutBtn.disabled = true;
    void enqueue(async () => {
      try {
        applyResponse(await woundCompositeGenerateOutline(skinRoot, s.skinName!, s.species || null, s.lockedPart ? [s.lockedPart] : null, s.mirror));
        showToast(t("woundView.genOutlineDone"), "info");
      } catch (err) { showToast((err as ApiError)?.message ?? String(err), "error"); }
      finally { genOutBtn.disabled = false; }
    });
  });

  function syncToolbarAndPlaceholder(): void {
    const s = getWoundState();
    for (const ch of CHANNELS) {
      const btn = channelBtns.get(ch)!;
      btn.textContent = t(`woundView.channel.${ch}`);
      btn.classList.toggle("btn-primary", s.channel === ch);
    }
    mirrorTxt.textContent = t("woundView.mirrorToggle"); mirrorWrap.title = t("woundView.mirrorToggleTip");
    boxesTxt.textContent = t("woundView.boxesToggle");
    symCtrl.refresh();
    genOutBtn.textContent = t("woundView.genOutlineBtn"); fitBtn.textContent = t("woundView.fitBtn");
    mirrorCb.checked = s.mirror; boxesCb.checked = s.showBoxes;
    genOutBtn.disabled = !s.loaded || !s.skinName; fitBtn.disabled = !s.loaded;
    const skin = sessionStore.getState().currentSkinName;
    placeholderEl.textContent = !skin ? t("woundView.notSelected")
      : s.loading && !s.loaded ? t("woundView.loading") : s.error ? `${t("woundView.loadFailed")}: ${s.error}` : "";
    placeholderEl.style.display = placeholderEl.textContent ? "flex" : "none";
  }

  function syncSession(): void {
    const active = sessionStore.getState().woundCompositeActive;
    const entered = active && !wasActive;
    wasActive = active;
    root.style.display = active ? "flex" : "none";
    updateCursor();
    if (!active) return;
    const sig = currentLoadSig();
    // 从单件画布切回且组合画布无脏改动时重载，及时同步单件精修的最新像素。
    if (sig !== lastLoadSig || (entered && getWoundState().dirtyFiles.length === 0)) { lastLoadSig = sig; void loadComposite(skinRoot); }
    syncToolbarAndPlaceholder(); scheduleDraw();
  }

  const ro = new ResizeObserver((entries) => {
    const rect = entries[0]?.contentRect;
    if (!rect) return;
    stageW = Math.max(0, Math.floor(rect.width)); stageH = Math.max(0, Math.floor(rect.height));
    if (!hasAutoFit && getWoundState().loaded && stageW > 20 && stageH > 20) fitView(); else scheduleDraw();
  });
  ro.observe(stageEl);

  const unsubWound = subscribeWoundState(() => {
    rebuildSourceCanvas(); syncToolbarAndPlaceholder();
    if (!hasAutoFit && getWoundState().loaded && stageW > 20 && stageH > 20) fitView(); else scheduleDraw();
    updateStatusBar();
  });
  const unsubSession = sessionStore.subscribe(syncSession);
  const unsubLang = subscribeLang(() => { syncToolbarAndPlaceholder(); updateStatusBar(); });

  const runSurfacePatch = (fn: (skin: string, sp: string | null) => Promise<WoundCompositeResponse>, replace = false) => async (): Promise<void> => {
    const s = getWoundState();
    if (s.skinName) await enqueue(async () => { applyResponse(await fn(s.skinName!, s.species || null), replace); });
  };

  const unregisterSurface = registerPaintSurface({
    id: "woundComposite",
    isActive: () => sessionStore.getState().woundCompositeActive,
    isDirty: () => getWoundState().dirtyFiles.length > 0,
    getDirtyLabel: () => t("woundView.dirtyLabel"),
    canUndo: () => getWoundState().canUndo,
    canRedo: () => getWoundState().canRedo,
    undo: runSurfacePatch((skin, sp) => woundCompositeUndo(skinRoot, skin, sp)),
    redo: runSurfacePatch((skin, sp) => woundCompositeRedo(skinRoot, skin, sp)),
    discard: runSurfacePatch((skin, sp) => woundCompositeDiscard(skinRoot, skin, sp), true),
    save: async () => {
      const s = getWoundState();
      if (!s.skinName) return;
      await enqueue(async () => {
        const res = await woundCompositeSave(skinRoot, s.skinName!, s.species || null);
        markCompositeSaved();
        if (res.savedFiles.length > 0) {
          bumpPartListVersion();
          // 先记录自触发的版本签名，防止触发 `loadComposite` 重建后端会话而清空保存前的撤销栈。
          const cur = sessionStore.getState();
          lastLoadSig = `${cur.currentSkinName ?? ""}::${cur.woundSpecies}::${(cur.woundViewVersion ?? 0) + 1}`;
          bumpWoundViewVersion();
          showToast(fmtWoundText("woundView.savedToast", { count: res.savedFiles.length }), "info");
        } else { showToast(t("woundView.noDirtyToast"), "info"); }
      });
    },
  });

  window.addEventListener("mousemove", onWinMove); window.addEventListener("mouseup", onWinUp);
  window.addEventListener("keydown", onKeyDown); window.addEventListener("keyup", onKeyUp); window.addEventListener("blur", onBlur);
  syncToolbarAndPlaceholder(); updateStatusBar(); syncSession();

  return () => {
    if (rafId) window.cancelAnimationFrame(rafId);
    ro.disconnect(); symCtrl.destroy(); unregisterSurface(); unsubWound(); unsubSession(); unsubLang();
    window.removeEventListener("mousemove", onWinMove); window.removeEventListener("mouseup", onWinUp);
    window.removeEventListener("keydown", onKeyDown); window.removeEventListener("keyup", onKeyUp); window.removeEventListener("blur", onBlur);
    root.remove();
  };
}
