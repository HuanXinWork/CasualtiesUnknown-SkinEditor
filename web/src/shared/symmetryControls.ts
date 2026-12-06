// 双画布复用的紧凑对称轴控制条（关 / X / Y / XY 分段按钮、锁轴、居中重置与只读坐标）。

import { subscribeLang, t } from "../i18n";
import {
  formatAxisPx,
  hasSymmetryX,
  hasSymmetryY,
  resolveAxis2,
  type SymmetryAxisState,
  type SymmetryMode,
} from "./symmetry";

const MODES: readonly SymmetryMode[] = ["none", "x", "y", "xy"];

const ICON_LOCK_CLOSED =
  '<svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<rect x="3.5" y="7.5" width="9" height="6" rx="1.2"/>' +
  '<path d="M5.5 7.5V5.2a2.5 2.5 0 0 1 5 0v2.3"/>' +
  "</svg>";

const ICON_LOCK_OPEN =
  '<svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<rect x="3.5" y="7.5" width="9" height="6" rx="1.2"/>' +
  '<path d="M5.5 7.5V5.2a2.5 2.5 0 0 1 4.6-1.3"/>' +
  "</svg>";

const ICON_CENTER =
  '<svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true">' +
  '<circle cx="8" cy="8" r="3.2"/>' +
  '<path d="M8 2v2.2M8 11.8V14M2 8h2.2M11.8 8H14"/>' +
  "</svg>";

export interface SymmetryControlsSnapshot extends SymmetryAxisState {
  width: number;
  height: number;
  shortcutHint?: string;
}

export interface SymmetryControlsOptions {
  showLabel?: boolean;
  compact?: boolean;
  getState: () => SymmetryControlsSnapshot;
  onModeChange: (mode: SymmetryMode) => void;
  onLockedChange: (locked: boolean) => void;
  onResetAxis: () => void;
}

export interface SymmetryControlsHandle {
  refresh(): void;
  destroy(): void;
}

export function mountSymmetryControls(
  host: HTMLElement,
  opts: SymmetryControlsOptions,
): SymmetryControlsHandle {
  const wrap = document.createElement("div");
  wrap.className = opts.compact ? "sym-bar sym-bar-compact" : "sym-bar";
  wrap.innerHTML =
    (opts.showLabel ? `<span class="sym-label" data-role="sym-label"></span>` : "") +
    `<div class="sym-seg" role="group">` +
    MODES.map(
      (m) =>
        `<button type="button" class="sym-btn sym-mode-${m}" data-sym-mode="${m}"></button>`,
    ).join("") +
    `</div>` +
    `<button type="button" class="sym-btn sym-icon-btn" data-role="sym-lock">${ICON_LOCK_OPEN}</button>` +
    `<button type="button" class="sym-btn sym-icon-btn" data-role="sym-reset">${ICON_CENTER}</button>` +
    `<span class="mono sym-coord" data-role="sym-coord"></span>`;
  host.appendChild(wrap);

  const labelEl = wrap.querySelector<HTMLSpanElement>('[data-role="sym-label"]');
  const segEl = wrap.querySelector<HTMLDivElement>(".sym-seg")!;
  const modeBtns = new Map(
    MODES.map((m) => {
      const btn = wrap.querySelector<HTMLButtonElement>(`[data-sym-mode="${m}"]`)!;
      btn.addEventListener("click", () => opts.onModeChange(m));
      return [m, btn] as const;
    }),
  );
  const lockBtn = wrap.querySelector<HTMLButtonElement>('[data-role="sym-lock"]')!;
  const resetBtn = wrap.querySelector<HTMLButtonElement>('[data-role="sym-reset"]')!;
  const coordEl = wrap.querySelector<HTMLSpanElement>('[data-role="sym-coord"]')!;

  lockBtn.addEventListener("click", () => {
    const cur = opts.getState();
    opts.onLockedChange(!cur.locked);
  });
  resetBtn.addEventListener("click", () => opts.onResetAxis());

  function refresh(): void {
    const st = opts.getState();
    const active = st.mode !== "none";
    const keyHint = st.shortcutHint ? ` (${st.shortcutHint})` : "";
    if (labelEl) {
      labelEl.textContent = t("symmetry.label");
      labelEl.title = `${t("symmetry.tooltip")}${keyHint}`;
    }
    segEl.setAttribute("aria-label", t("symmetry.label"));

    const labels: Record<SymmetryMode, [string, string]> = {
      none: [t("symmetry.off"), `${t("symmetry.offTip")}${keyHint}`],
      x: ["X", `${t("symmetry.xTip")}${keyHint}`],
      y: ["Y", `${t("symmetry.yTip")}${keyHint}`],
      xy: ["XY", `${t("symmetry.xyTip")}${keyHint}`],
    };
    for (const m of MODES) {
      const btn = modeBtns.get(m)!;
      btn.textContent = labels[m][0];
      btn.title = labels[m][1];
      btn.classList.toggle("active", st.mode === m);
      btn.setAttribute("aria-pressed", String(st.mode === m));
    }

    lockBtn.innerHTML = st.locked ? ICON_LOCK_CLOSED : ICON_LOCK_OPEN;
    lockBtn.classList.toggle("active", active && st.locked);
    lockBtn.disabled = !active;
    lockBtn.title = st.locked ? t("symmetry.unlockTip") : t("symmetry.lockTip");
    lockBtn.setAttribute("aria-pressed", String(st.locked));

    const hasCustomX = hasSymmetryX(st.mode) && st.axisX2 !== null && st.axisX2 !== st.width;
    const hasCustomY = hasSymmetryY(st.mode) && st.axisY2 !== null && st.axisY2 !== st.height;
    const isOffset = hasCustomX || hasCustomY;
    resetBtn.disabled = !active || st.width <= 0 || st.height <= 0 || !isOffset;
    resetBtn.title = t("symmetry.resetTip");

    if (!active || st.width <= 0 || st.height <= 0) {
      coordEl.textContent = "";
      coordEl.hidden = true;
      return;
    }
    const axText = formatAxisPx(resolveAxis2(st.axisX2, st.width));
    const ayText = formatAxisPx(resolveAxis2(st.axisY2, st.height));
    coordEl.textContent =
      st.mode === "x" ? `X:${axText}` : st.mode === "y" ? `Y:${ayText}` : `${axText},${ayText}`;
    coordEl.title = t("symmetry.dragHint");
    coordEl.hidden = false;
  }

  const unsubLang = subscribeLang(refresh);
  refresh();

  return {
    refresh,
    destroy(): void {
      unsubLang();
      wrap.remove();
    },
  };
}
