// 中右医疗终端 CRT 实时仿真预览面板（挂于 #app-sidebar-preview，选中任意 WoundView 项时显示）。

import { sessionStore } from "../stateStore";
import { currentLang, subscribeLang, t } from "../i18n";
import {
  composeTerminalSimImageData,
  getWoundState,
  isWoundViewSelection,
  loadComposite,
  resolveEffectiveWoundTheme,
  setWoundUiState,
  subscribeWoundState,
} from "./sharedCache";

export function mountWoundTerminalPreview(container: HTMLElement, skinRoot: string): () => void {
  const root = document.createElement("div");
  root.className = "wound-terminal-preview";
  root.style.cssText =
    "display:none;flex:1;min-height:0;width:100%;height:100%;flex-direction:column;gap:6px;" +
    "padding:8px;box-sizing:border-box;overflow:hidden;font-size:12px;";

  const ctrlRow = document.createElement("div");
  ctrlRow.style.cssText =
    "flex:none;display:flex;align-items:center;gap:6px;flex-wrap:wrap;" +
    "padding-bottom:6px;border-bottom:1px solid rgba(var(--border-rgb),var(--border-opacity));";

  const dmgLabel = document.createElement("span");
  dmgLabel.style.cssText = "flex:none;font-size:11px;opacity:0.85;";

  const dmgSlider = document.createElement("input");
  dmgSlider.type = "range";
  dmgSlider.min = "0";
  dmgSlider.max = "100";
  dmgSlider.step = "1";
  dmgSlider.value = "0";
  dmgSlider.style.cssText = "flex:1;min-width:72px;accent-color:var(--primary);cursor:pointer;";

  const dmgVal = document.createElement("span");
  dmgVal.className = "mono";
  dmgVal.style.cssText = "flex:none;min-width:34px;text-align:right;font-size:11px;font-weight:600;";

  const armorWrap = document.createElement("label");
  armorWrap.style.cssText =
    "flex:none;display:inline-flex;align-items:center;gap:4px;cursor:pointer;user-select:none;font-size:11px;";
  const armorCb = document.createElement("input");
  armorCb.type = "checkbox";
  const armorText = document.createElement("span");
  armorWrap.append(armorCb, armorText);

  ctrlRow.append(dmgLabel, dmgSlider, dmgVal, armorWrap);

  const stage = document.createElement("div");
  stage.style.cssText =
    "flex:1;min-height:180px;position:relative;border-radius:var(--radius-panel);overflow:hidden;" +
    "border:1px solid rgba(var(--border-rgb),var(--border-opacity));";

  const canvas = document.createElement("canvas");
  canvas.style.cssText = "display:block;width:100%;height:100%;";
  const ctx = canvas.getContext("2d");
  stage.appendChild(canvas);

  root.append(ctrlRow, stage);
  container.appendChild(root);

  const simCanvas = document.createElement("canvas");
  const simCtx = simCanvas.getContext("2d");

  let viewW = 0;
  let viewH = 0;
  let rafId = 0;
  let reloadTimer: number | null = null;
  let lastTargetSig = "";
  let lastLayerVer = sessionStore.getState().layerSnapshotVersion ?? 0;
  let lastWoundVer = sessionStore.getState().woundViewVersion ?? 0;

  function rebuildSimImage(): void {
    const s = getWoundState();
    if (!s.loaded) return;
    const img = composeTerminalSimImageData(s, currentLang());
    if (simCanvas.width !== img.width || simCanvas.height !== img.height) {
      simCanvas.width = img.width;
      simCanvas.height = img.height;
    }
    simCtx?.putImageData(img, 0, 0);
  }

  function drawCornerBrackets(
    c: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    len: number,
  ): void {
    c.beginPath();
    c.moveTo(x, y + len); c.lineTo(x, y); c.lineTo(x + len, y);
    c.moveTo(x + w - len, y); c.lineTo(x + w, y); c.lineTo(x + w, y + len);
    c.moveTo(x, y + h - len); c.lineTo(x, y + h); c.lineTo(x + len, y + h);
    c.moveTo(x + w - len, y + h); c.lineTo(x + w, y + h); c.lineTo(x + w, y + h - len);
    c.stroke();
  }

  function drawEcgTrace(
    c: CanvasRenderingContext2D,
    x: number,
    y: number,
    w: number,
    h: number,
    damage: number,
    color: string,
    dpr: number,
  ): void {
    const midY = y + h * 0.56;
    const cycles = damage >= 75 ? 4 : damage >= 35 ? 3 : 2;
    const amp = (damage >= 98 ? 0.08 : 0.42) * h;
    c.save();
    c.strokeStyle = color;
    c.lineWidth = Math.max(1.2, 1.35 * dpr);
    c.lineJoin = "round";
    c.beginPath();
    const steps = Math.max(48, Math.round(w / (2 * dpr)));
    for (let i = 0; i <= steps; i++) {
      const frac = i / steps;
      const phase = (frac * cycles) % 1;
      let dy = 0;
      if (damage < 98) {
        if (phase > 0.14 && phase < 0.22) dy = -Math.sin(((phase - 0.14) / 0.08) * Math.PI) * amp * 0.28;
        else if (phase >= 0.30 && phase < 0.34) dy = ((phase - 0.30) / 0.04) * amp * 0.25;
        else if (phase >= 0.34 && phase < 0.39) dy = (0.25 - ((phase - 0.34) / 0.05) * 1.25) * amp;
        else if (phase >= 0.39 && phase < 0.44) dy = (-1.0 + ((phase - 0.39) / 0.05) * 1.45) * amp;
        else if (phase >= 0.44 && phase < 0.48) dy = (0.45 - ((phase - 0.44) / 0.04) * 0.45) * amp;
        else if (phase >= 0.58 && phase < 0.72) dy = -Math.sin(((phase - 0.58) / 0.14) * Math.PI) * amp * 0.36;
      }
      const px = x + frac * w;
      const py = midY + dy;
      if (i === 0) c.moveTo(px, py);
      else c.lineTo(px, py);
    }
    c.stroke();
    c.restore();
  }

  function drawNow(): void {
    rafId = 0;
    if (!ctx || !isWoundViewSelection(sessionStore.getState()) || viewW <= 4 || viewH <= 4) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const bw = Math.max(1, Math.round(viewW * dpr));
    const bh = Math.max(1, Math.round(viewH * dpr));
    if (canvas.width !== bw || canvas.height !== bh) {
      canvas.width = bw;
      canvas.height = bh;
    }

    const s = getWoundState();
    const sess = sessionStore.getState();
    const lang = currentLang();
    const theme = resolveEffectiveWoundTheme(s.config, sess.woundSpecies, lang);
    const isCrit = s.damage >= 75;
    const activeTextColor = isCrit ? theme.panelCritTextColor : theme.panelTextColor;
    const ecgColor = isCrit ? theme.panelCritTextColor : theme.panelAccentColor;

    // 1. CRT 暗屏底色与边缘暗角
    ctx.fillStyle = theme.panelColor;
    ctx.fillRect(0, 0, bw, bh);
    const grad = ctx.createRadialGradient(bw * 0.5, bh * 0.5, Math.min(bw, bh) * 0.25, bw * 0.5, bh * 0.5, Math.max(bw, bh) * 0.75);
    grad.addColorStop(0, "rgba(0,0,0,0)");
    grad.addColorStop(1, "rgba(0,0,0,0.34)");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, bw, bh);

    // 2. 细微 CRT 水平扫描线
    ctx.fillStyle = "rgba(0, 0, 0, 0.13)";
    const scanStep = Math.max(2, Math.round(3 * dpr));
    for (let y = 0; y < bh; y += scanStep) {
      ctx.fillRect(0, y, bw, Math.max(1, Math.floor(dpr)));
    }

    // 3. 装饰边框与上下分隔线
    const pad = Math.round(8 * dpr);
    const headerH = Math.round(24 * dpr);
    const footerH = Math.round(34 * dpr);
    ctx.strokeStyle = theme.panelAccentColor;
    ctx.globalAlpha = 0.75;
    ctx.lineWidth = Math.max(1, 1.4 * dpr);
    drawCornerBrackets(ctx, pad, pad, bw - pad * 2, bh - pad * 2, Math.round(11 * dpr));

    ctx.globalAlpha = 0.35;
    ctx.beginPath();
    ctx.moveTo(pad + 4 * dpr, pad + headerH);
    ctx.lineTo(bw - pad - 4 * dpr, pad + headerH);
    ctx.moveTo(pad + 4 * dpr, bh - pad - footerH);
    ctx.lineTo(bw - pad - 4 * dpr, bh - pad - footerH);
    ctx.stroke();
    ctx.globalAlpha = 1;

    // 4. 顶部物种标题与生命状态文字
    const titleText = theme.speciesLabel || (sess.woundSpecies || "EXPERIMENT").toUpperCase();
    const statusKey = s.armorMode
      ? "woundView.preview.statusArmor"
      : isCrit
        ? "woundView.preview.statusCritical"
        : s.damage > 0
          ? "woundView.preview.statusDamaged"
          : "woundView.preview.statusNominal";
    const statusText = `${t(statusKey)} ${100 - s.damage}%`;

    ctx.fillStyle = activeTextColor;
    ctx.font = `600 ${Math.round(11 * dpr)}px ui-monospace, Consolas, monospace`;
    ctx.textBaseline = "middle";
    ctx.textAlign = "left";
    ctx.fillText(titleText, pad + 6 * dpr, pad + headerH * 0.5);
    ctx.textAlign = "right";
    ctx.fillText(statusText, bw - pad - 6 * dpr, pad + headerH * 0.5);

    // 5. 中央仿真身体（硬边缘像素渲染）
    const bodyTop = pad + headerH + Math.round(6 * dpr);
    const bodyH = Math.max(16, bh - bodyTop - pad - footerH - Math.round(6 * dpr));
    const bodyW = Math.max(16, bw - pad * 2 - Math.round(12 * dpr));
    if (s.loaded && simCanvas.width > 0 && simCanvas.height > 0) {
      const scale = Math.min(bodyW / simCanvas.width, bodyH / simCanvas.height);
      const dw = Math.max(1, Math.round(simCanvas.width * scale));
      const dh = Math.max(1, Math.round(simCanvas.height * scale));
      const dx = Math.round((bw - dw) * 0.5);
      const dy = Math.round(bodyTop + (bodyH - dh) * 0.5);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(simCanvas, dx, dy, dw, dh);
    }

    // 6. 底部心电图（ECG）
    drawEcgTrace(ctx, pad + 6 * dpr, bh - pad - footerH + 3 * dpr, bw - pad * 2 - 12 * dpr, footerH - 6 * dpr, s.damage, ecgColor, dpr);
  }

  function scheduleDraw(): void {
    if (rafId) return;
    rafId = window.requestAnimationFrame(drawNow);
  }

  function scheduleReload(delayMs: number): void {
    if (reloadTimer !== null) window.clearTimeout(reloadTimer);
    reloadTimer = window.setTimeout(() => {
      reloadTimer = null;
      if (isWoundViewSelection(sessionStore.getState())) {
        void loadComposite(skinRoot);
      }
    }, delayMs);
  }

  function syncControls(): void {
    const s = getWoundState();
    dmgLabel.textContent = t("woundView.preview.damage");
    armorText.textContent = t("woundView.preview.armor");
    dmgSlider.value = String(s.damage);
    dmgVal.textContent = `${s.damage}%`;
    dmgVal.style.color = s.damage >= 75 ? "var(--danger-color)" : "";
    armorCb.checked = s.armorMode;
  }

  function syncSession(): void {
    const sess = sessionStore.getState();
    const visible = isWoundViewSelection(sess);
    root.style.display = visible ? "flex" : "none";

    const layerChanged = sess.layerSnapshotVersion !== lastLayerVer;
    const woundVerChanged = sess.woundViewVersion !== lastWoundVer;
    lastLayerVer = sess.layerSnapshotVersion;
    lastWoundVer = sess.woundViewVersion;
    if (!visible) return;

    const targetSig = `${sess.currentSkinName ?? ""}::${sess.woundSpecies}`;
    const targetChanged = targetSig !== lastTargetSig;
    if (targetChanged || woundVerChanged) {
      lastTargetSig = targetSig;
      if (!sess.woundCompositeActive || !getWoundState().loaded || targetChanged) {
        void loadComposite(skinRoot);
      }
    } else if (layerChanged && !sess.woundCompositeActive) {
      // 单部件画布实时绘制会高频递增 layerSnapshotVersion，去抖拉取后端会话以保持终端同步。
      scheduleReload(120);
    }
    scheduleDraw();
  }

  dmgSlider.addEventListener("input", () => setWoundUiState({ damage: Number(dmgSlider.value) }));
  armorCb.addEventListener("change", () => setWoundUiState({ armorMode: armorCb.checked }));

  const ro = new ResizeObserver((entries) => {
    const rect = entries[0]?.contentRect;
    if (!rect) return;
    viewW = Math.max(0, Math.floor(rect.width));
    viewH = Math.max(0, Math.floor(rect.height));
    scheduleDraw();
  });
  ro.observe(stage);

  const unsubWound = subscribeWoundState(() => {
    syncControls();
    rebuildSimImage();
    scheduleDraw();
  });
  const unsubSession = sessionStore.subscribe(syncSession);
  const unsubLang = subscribeLang(() => {
    syncControls();
    rebuildSimImage();
    scheduleDraw();
  });

  syncControls();
  rebuildSimImage();
  syncSession();

  return () => {
    if (rafId) window.cancelAnimationFrame(rafId);
    if (reloadTimer !== null) window.clearTimeout(reloadTimer);
    ro.disconnect();
    unsubWound();
    unsubSession();
    unsubLang();
    root.remove();
  };
}
