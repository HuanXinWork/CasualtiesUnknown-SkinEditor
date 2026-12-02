// 主界面立绘眨眼与选角白框实时预览画布（支持左键拖拽画布微调偏移）。

import type { MenuTextureSlot } from "../apiClient/menu";
import { currentLang, subscribeLang, t } from "../i18n";
import {
  clampMenuOffset,
  commitMenuPendingSave,
  getMenuStateSnapshot,
  resolveEffectiveMenuSettings,
  retainMenuSharedState,
  setMenuPreviewTab,
  updateMenuConfigFields,
  type MenuSlotPreview,
  type ResolvedMenuSettings,
} from "./sharedState";

const MENU_REF_W = 1920;
const SELECT_REF_H = 260;
const BLINK_STEPS = [
  { slot: "portrait", ms: 2000 },
  { slot: "blink1", ms: 60 },
  { slot: "blink2", ms: 75 },
  { slot: "blink1", ms: 60 },
] as const;

export function mountMenuPreview(container: HTMLElement, skinRoot: string): () => void {
  container.classList.add("panel", "preview-canvas");
  container.style.cssText += "display:flex;flex-direction:column;height:100%;box-sizing:border-box;";
  container.innerHTML = "";

  let showOutline = true;
  let showSelectFrame = true;
  let blinkPlaying = true;
  let blinkStepIdx = 0;
  let blinkTimer: number | null = null;
  let lastStageScale = 0.15;
  let dragging = false;
  let dragStart = { x: 0, y: 0, ox: 0, oy: 0, scale: 0.15 };

  const topBar = document.createElement("div");
  topBar.style.cssText = "flex:none;display:flex;flex-wrap:wrap;align-items:center;gap:4px;padding:6px 8px;border-bottom:1px solid rgba(var(--border-rgb),var(--border-opacity));font-size:11px;";
  const tabGroup = document.createElement("div");
  tabGroup.style.cssText = "display:inline-flex;gap:3px;";
  const tabPortraitBtn = makeCompactBtn();
  const tabSelectBtn = makeCompactBtn();
  tabGroup.append(tabPortraitBtn, tabSelectBtn);

  const outlineCtrl = makeToggleCheckbox(showOutline, () => { showOutline = outlineCtrl.cb.checked; draw(); });
  const selectFrameCtrl = makeToggleCheckbox(showSelectFrame, () => { showSelectFrame = selectFrameCtrl.cb.checked; draw(); });
  const blinkBtn = makeCompactBtn();
  topBar.append(tabGroup, outlineCtrl.wrap, blinkBtn, selectFrameCtrl.wrap);

  const stageWrap = document.createElement("div");
  stageWrap.style.cssText = "flex:1;min-height:170px;position:relative;overflow:hidden;display:flex;align-items:center;justify-content:center;background:var(--background);";
  const canvas = document.createElement("canvas");
  canvas.style.cssText = "display:block;width:100%;height:100%;cursor:grab;touch-action:none;";
  const placeholderEl = document.createElement("div");
  placeholderEl.style.cssText = "position:absolute;inset:0;display:flex;align-items:center;justify-content:center;padding:16px;text-align:center;font-size:12px;opacity:0.7;pointer-events:none;";
  stageWrap.append(canvas, placeholderEl);

  const footer = document.createElement("div");
  footer.className = "editor-status-bar";
  const readoutEl = document.createElement("span");
  readoutEl.className = "editor-status-item mono";
  const dragHintEl = document.createElement("span");
  dragHintEl.className = "editor-status-item";
  dragHintEl.style.marginLeft = "auto";
  footer.append(readoutEl, dragHintEl);
  container.append(topBar, stageWrap, footer);

  const ctx = canvas.getContext("2d");
  const clearBlinkTimer = (): void => {
    if (blinkTimer !== null) { window.clearTimeout(blinkTimer); blinkTimer = null; }
  };

  function scheduleNextBlinkTick(): void {
    clearBlinkTimer();
    const snap = getMenuStateSnapshot();
    if (!blinkPlaying || snap.activeTab !== "portrait" || !snap.skinName) return;
    const step = BLINK_STEPS[blinkStepIdx] ?? BLINK_STEPS[0];
    blinkTimer = window.setTimeout(() => {
      blinkTimer = null;
      const cur = getMenuStateSnapshot();
      if (!blinkPlaying || cur.activeTab !== "portrait" || !cur.skinName) return;
      blinkStepIdx = (blinkStepIdx + 1) % BLINK_STEPS.length;
      draw();
      scheduleNextBlinkTick();
    }, step.ms);
  }

  function applyTextsAndControls(): void {
    const snap = getMenuStateSnapshot();
    const isPortrait = snap.activeTab === "portrait";
    tabPortraitBtn.textContent = t("menuPanel.tabPortrait");
    tabSelectBtn.textContent = t("menuPanel.tabSelect");
    tabPortraitBtn.classList.toggle("btn-primary", isPortrait);
    tabSelectBtn.classList.toggle("btn-primary", !isPortrait);
    outlineCtrl.label.textContent = t("menuPanel.showOutline");
    selectFrameCtrl.label.textContent = t("menuPanel.showSelectFrame");
    blinkBtn.textContent = blinkPlaying ? t("menuPanel.blinkPause") : t("menuPanel.blinkPlay");
    blinkBtn.classList.toggle("btn-primary", blinkPlaying);
    outlineCtrl.wrap.style.display = isPortrait ? "inline-flex" : "none";
    blinkBtn.style.display = isPortrait ? "" : "none";
    selectFrameCtrl.wrap.style.display = isPortrait ? "none" : "inline-flex";
    dragHintEl.textContent = t("menuPanel.dragHint");
    placeholderEl.textContent = t("menuPanel.noSkin");
    placeholderEl.style.display = snap.skinName ? "none" : "flex";
    canvas.style.cursor = snap.skinName ? (dragging ? "grabbing" : "grab") : "default";
  }

  function draw(): void {
    if (!ctx) return;
    const rect = stageWrap.getBoundingClientRect();
    const cssW = Math.max(120, Math.round(rect.width));
    const cssH = Math.max(120, Math.round(rect.height));
    const dpr = window.devicePixelRatio || 1;
    const targetW = Math.max(1, Math.round(cssW * dpr));
    const targetH = Math.max(1, Math.round(cssH * dpr));
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cssW, cssH);

    const snap = getMenuStateSnapshot();
    if (!snap.skinName) {
      readoutEl.textContent = "";
      return;
    }

    const resolved = resolveEffectiveMenuSettings(snap.config, snap.species, currentLang());
    // 默认及 pointFilter=true 保持像素锐利，仅显式 false 时启用双线性采样。
    ctx.imageSmoothingEnabled = resolved.pointFilter === false;

    if (snap.activeTab === "portrait") {
      lastStageScale = drawPortraitMode(ctx, cssW, cssH, snap.slots, resolved, showOutline, blinkStepIdx);
      readoutEl.textContent = `X:${fmtNum(resolved.portraitOffsetX)} Y:${fmtNum(resolved.portraitOffsetY)} ×${resolved.portraitScale.toFixed(2)}`;
    } else {
      lastStageScale = drawSelectMode(ctx, cssW, cssH, snap.slots, resolved, showSelectFrame, snap.species || snap.skinName);
      readoutEl.textContent = `X:${fmtNum(resolved.selectOffsetX)} Y:${fmtNum(resolved.selectOffsetY)} ×${resolved.selectScale.toFixed(2)}`;
    }
  }

  tabPortraitBtn.addEventListener("click", () => setMenuPreviewTab("portrait"));
  tabSelectBtn.addEventListener("click", () => setMenuPreviewTab("select"));
  blinkBtn.addEventListener("click", () => {
    blinkPlaying = !blinkPlaying;
    blinkStepIdx = blinkPlaying ? 1 : 0;
    if (blinkPlaying) scheduleNextBlinkTick();
    else clearBlinkTimer();
    applyTextsAndControls();
    draw();
  });

  canvas.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    const snap = getMenuStateSnapshot();
    if (!snap.skinName) return;
    const resolved = resolveEffectiveMenuSettings(snap.config, snap.species, currentLang());
    dragging = true;
    dragStart = {
      x: e.clientX,
      y: e.clientY,
      ox: snap.activeTab === "portrait" ? resolved.portraitOffsetX : resolved.selectOffsetX,
      oy: snap.activeTab === "portrait" ? resolved.portraitOffsetY : resolved.selectOffsetY,
      scale: Math.max(0.02, lastStageScale),
    };
    canvas.setPointerCapture(e.pointerId);
    canvas.style.cursor = "grabbing";
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const nextX = clampMenuOffset(Math.round(dragStart.ox + (e.clientX - dragStart.x) / dragStart.scale));
    // Unity RectTransform +Y 向上，Canvas 坐标 +Y 向下，因此垂直拖拽需反向映射。
    const nextY = clampMenuOffset(Math.round(dragStart.oy - (e.clientY - dragStart.y) / dragStart.scale));
    const tab = getMenuStateSnapshot().activeTab;
    updateMenuConfigFields(
      tab === "portrait" ? { portraitOffsetX: nextX, portraitOffsetY: nextY } : { selectOffsetX: nextX, selectOffsetY: nextY },
      { deferSave: true, reason: "offsets" },
    );
  });

  const finishDrag = (e: PointerEvent): void => {
    if (!dragging) return;
    dragging = false;
    if (canvas.hasPointerCapture(e.pointerId)) canvas.releasePointerCapture(e.pointerId);
    canvas.style.cursor = getMenuStateSnapshot().skinName ? "grab" : "default";
    commitMenuPendingSave();
  };
  canvas.addEventListener("pointerup", finishDrag);
  canvas.addEventListener("pointercancel", finishDrag);

  const resizeObserver = new ResizeObserver(draw);
  resizeObserver.observe(stageWrap);
  const unsubShared = retainMenuSharedState(skinRoot, (reason) => {
    applyTextsAndControls();
    if (reason === "tab" || reason === "all") {
      blinkStepIdx = 0;
      scheduleNextBlinkTick();
    }
    draw();
  });
  const unsubLang = subscribeLang(() => {
    applyTextsAndControls();
    draw();
  });

  applyTextsAndControls();
  scheduleNextBlinkTick();
  draw();

  return () => {
    clearBlinkTimer();
    resizeObserver.disconnect();
    unsubShared();
    unsubLang();
  };
}

function makeCompactBtn(): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "btn";
  btn.style.cssText = "padding:2px 7px;font-size:11px;line-height:1.35;";
  return btn;
}

function makeToggleCheckbox(checked: boolean, onChange: () => void) {
  const wrap = document.createElement("label");
  wrap.style.cssText = "display:inline-flex;align-items:center;gap:3px;cursor:pointer;margin-left:auto;user-select:none;";
  const cb = document.createElement("input");
  cb.type = "checkbox";
  cb.checked = checked;
  cb.addEventListener("change", onChange);
  const label = document.createElement("span");
  wrap.append(cb, label);
  return { wrap, cb, label };
}

function drawPortraitMode(
  ctx: CanvasRenderingContext2D,
  cssW: number,
  cssH: number,
  slots: Partial<Record<MenuTextureSlot, MenuSlotPreview | null>>,
  resolved: ResolvedMenuSettings,
  showOutline: boolean,
  blinkStepIdx: number,
): number {
  const maxW = Math.max(60, cssW - 16);
  const maxH = Math.max(40, cssH - 16);
  let sw = maxW;
  let sh = (sw * 9) / 16;
  if (sh > maxH) {
    sh = maxH;
    sw = (sh * 16) / 9;
  }
  const sx = (cssW - sw) * 0.5;
  const sy = (cssH - sh) * 0.5;
  const stageScale = sw / MENU_REF_W;

  ctx.save();
  ctx.beginPath();
  ctx.rect(sx, sy, sw, sh);
  ctx.clip();

  const bgGrad = ctx.createLinearGradient(sx, sy, sx, sy + sh);
  bgGrad.addColorStop(0, "#080b12");
  bgGrad.addColorStop(0.65, "#111827");
  bgGrad.addColorStop(1, "#0b101b");
  ctx.fillStyle = bgGrad;
  ctx.fillRect(sx, sy, sw, sh);

  ctx.fillStyle = "#172030";
  ctx.beginPath();
  ctx.moveTo(sx, sy + sh * 0.86);
  ctx.lineTo(sx + sw * 0.48, sy + sh * 0.89);
  ctx.lineTo(sx + sw * 0.62, sy + sh);
  ctx.lineTo(sx, sy + sh);
  ctx.closePath();
  ctx.fill();

  const stepSlot = BLINK_STEPS[blinkStepIdx]?.slot ?? "portrait";
  const frame =
    stepSlot === "blink2"
      ? (slots.blink2 ?? slots.blink1 ?? slots.portrait ?? null)
      : stepSlot === "blink1"
        ? (slots.blink1 ?? slots.portrait ?? null)
        : (slots.portrait ?? null);
  const ref = slots.portrait ?? frame;

  if (frame && ref) {
    const fullStage = ref.origWidth / Math.max(1, ref.origHeight) >= 1.35;
    const baseBox = fullStage
      ? { x: sx, y: sy, w: sw, h: sh }
      : { x: sx + sw * 0.05, y: sy + sh * 0.12, w: sw * 0.44, h: sh * 0.78 };
    const fit = computeFitRect(baseBox, ref.origWidth, ref.origHeight, resolved.preserveAspect, 0.5, fullStage ? 0.5 : 1.0);
    const ox = resolved.portraitOffsetX * stageScale;
    const oy = -resolved.portraitOffsetY * stageScale;
    drawTransformed(ctx, frame.canvas, fit, resolved.portraitScale, ox, oy);
    if (showOutline && slots.outline) drawTransformed(ctx, slots.outline.canvas, fit, resolved.portraitScale, ox, oy);
    if (slots.shine) drawTransformed(ctx, slots.shine.canvas, fit, resolved.portraitScale, ox, oy);
  } else {
    ctx.strokeStyle = "rgba(255,255,255,0.22)";
    ctx.setLineDash([4, 4]);
    ctx.strokeRect(sx + sw * 0.08, sy + sh * 0.2, sw * 0.36, sh * 0.68);
    ctx.setLineDash([]);
    ctx.fillStyle = "rgba(255,255,255,0.58)";
    ctx.font = `${Math.max(10, Math.round(sh * 0.065))}px sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    wrapCanvasText(ctx, t("menuPanel.emptyPortraitHint"), sx + sw * 0.26, sy + sh * 0.54, sw * 0.32, 13);
  }

  drawMenuTitleMockup(ctx, sx + sw * 0.72 + resolved.titleOffsetX * stageScale, sy + sh * 0.34 - resolved.titleOffsetY * stageScale, sh);
  ctx.restore();
  ctx.strokeStyle = "rgba(128,128,128,0.45)";
  ctx.lineWidth = 1;
  ctx.strokeRect(sx + 0.5, sy + 0.5, sw - 1, sh - 1);
  return stageScale;
}

function drawSelectMode(
  ctx: CanvasRenderingContext2D,
  cssW: number,
  cssH: number,
  slots: Partial<Record<MenuTextureSlot, MenuSlotPreview | null>>,
  resolved: ResolvedMenuSettings,
  showSelectFrame: boolean,
  fallbackName: string,
): number {
  const cardW = Math.min(Math.max(120, cssW - 24), 236);
  const cardH = Math.min(Math.max(120, cssH - 16), 220);
  const cx = Math.round((cssW - cardW) * 0.5);
  const cy = Math.round((cssH - cardH) * 0.5);
  const slotH = Math.round(cardH * 0.74);
  const cardScale = slotH / SELECT_REF_H;

  ctx.fillStyle = "#111621";
  ctx.fillRect(cx, cy, cardW, cardH);

  ctx.save();
  ctx.beginPath();
  ctx.rect(cx, cy, cardW, slotH);
  ctx.clip();

  const inner = slots.selectInner ?? null;
  const frame = slots.selectFrame ?? null;
  const ref = inner ?? frame;
  if (ref) {
    const fit = computeFitRect({ x: cx + 10, y: cy + 10, w: cardW - 20, h: slotH - 20 }, ref.origWidth, ref.origHeight, resolved.selectPreserveAspect, 0.5, 0.5);
    const ox = resolved.selectOffsetX * cardScale;
    const oy = -resolved.selectOffsetY * cardScale;
    // select_frame 作为底层纯白选中轮廓，需先于 selectInner 绘制。
    if (showSelectFrame && frame) drawTransformed(ctx, frame.canvas, fit, resolved.selectScale, ox, oy);
    if (inner) drawTransformed(ctx, inner.canvas, fit, resolved.selectScale, ox, oy);
  } else {
    ctx.fillStyle = "rgba(255,255,255,0.58)";
    ctx.font = "11px sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    wrapCanvasText(ctx, t("menuPanel.emptySelectHint"), cx + cardW * 0.5, cy + slotH * 0.5, cardW - 24, 14);
  }
  ctx.restore();

  ctx.strokeStyle = "rgba(255,255,255,0.14)";
  ctx.beginPath();
  ctx.moveTo(cx, cy + slotH + 0.5);
  ctx.lineTo(cx + cardW, cy + slotH + 0.5);
  ctx.stroke();

  ctx.fillStyle = "#f3f4f6";
  ctx.font = "600 12px sans-serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  wrapCanvasText(ctx, resolved.selectName.trim() || fallbackName, cx + cardW * 0.5, cy + slotH + (cardH - slotH) * 0.5, cardW - 16, 14, 2);

  ctx.strokeStyle = showSelectFrame ? "rgba(255,255,255,0.55)" : "rgba(128,128,128,0.4)";
  ctx.lineWidth = 1;
  ctx.strokeRect(cx + 0.5, cy + 0.5, cardW - 1, cardH - 1);
  return cardScale;
}

function computeFitRect(box: { x: number; y: number; w: number; h: number }, srcW: number, srcH: number, preserveAspect: boolean, alignX: number, alignY: number) {
  if (!preserveAspect || srcW <= 0 || srcH <= 0) return { ...box };
  const scale = Math.min(box.w / srcW, box.h / srcH);
  const w = srcW * scale;
  const h = srcH * scale;
  return { x: box.x + (box.w - w) * alignX, y: box.y + (box.h - h) * alignY, w, h };
}

function drawTransformed(ctx: CanvasRenderingContext2D, img: HTMLCanvasElement, rect: { x: number; y: number; w: number; h: number }, scale: number, ox: number, oy: number): void {
  const dw = rect.w * scale;
  const dh = rect.h * scale;
  ctx.drawImage(img, rect.x + rect.w * 0.5 + ox - dw * 0.5, rect.y + rect.h * 0.5 + oy - dh * 0.5, dw, dh);
}

function drawMenuTitleMockup(ctx: CanvasRenderingContext2D, cx: number, cy: number, stageH: number): void {
  const titleSize = Math.max(9, Math.round(stageH * 0.095));
  const itemSize = Math.max(7, Math.round(stageH * 0.055));
  ctx.save();
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = "rgba(241,245,249,0.86)";
  ctx.font = `700 ${titleSize}px monospace`;
  ctx.fillText("CASUALTIES", cx, cy - titleSize * 0.6);
  ctx.fillStyle = "rgba(186,230,253,0.75)";
  ctx.fillText("UNKNOWN", cx, cy + titleSize * 0.45);
  ctx.fillStyle = "rgba(203,213,225,0.52)";
  ctx.font = `${itemSize}px monospace`;
  ["NEW RUN", "CONTINUE", "SETTINGS", "QUIT"].forEach((label, idx) => ctx.fillText(label, cx, cy + titleSize * 1.65 + idx * (itemSize * 1.45)));
  ctx.restore();
}

function wrapCanvasText(ctx: CanvasRenderingContext2D, text: string, cx: number, cy: number, maxWidth: number, lineHeight: number, maxLines = 3): void {
  const lines: string[] = [];
  let cur = "";
  for (const ch of text) {
    if (ch === "\n") {
      lines.push(cur);
      cur = "";
      continue;
    }
    const probe = cur + ch;
    if (cur && ctx.measureText(probe).width > maxWidth) {
      lines.push(cur);
      cur = ch;
    } else cur = probe;
  }
  if (cur || lines.length === 0) lines.push(cur);
  const shown = lines.slice(0, maxLines);
  if (lines.length > maxLines && shown.length > 0) shown[shown.length - 1] = `${shown[shown.length - 1].slice(0, -1)}…`;
  const startY = cy - ((shown.length - 1) * lineHeight) * 0.5;
  shown.forEach((line, idx) => ctx.fillText(line, cx, startY + idx * lineHeight));
}

const fmtNum = (v: number): string => (Number.isInteger(v) ? String(v) : v.toFixed(1));
