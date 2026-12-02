// 医疗面板共享状态缓存、坐标命中检测与前端双模式（编辑态 / SkinSync 终端态）离屏像素合成。

import {
  decodeRgbaB64, loadWoundComposite, loadWoundViewConfig,
  type ApiError, type WoundBufferPatch, type WoundCompositeChannel,
  type WoundCompositeEndStrokeResult, type WoundCompositeResponse,
  type WoundLocaleEntry, type WoundPartState, type WoundViewConfig,
} from "../apiClient";
import { sessionStore } from "../stateStore";
import { notifyPaintSurfaceState } from "../stateStore/surfaceRegistry";
import { t, type Lang } from "../i18n";

export const OVERLAY_DISFIGURED = "disfiguredExpWound";
export const OVERLAY_EYE_GONE = "eyeGoneExpWound";
export const WOUND_SPECIES_LIST = ["", "Experiment", "Milky", "Dune"] as const;

export const DEFAULT_WOUND_COLORS = {
  panelColor: "#2D4230",
  panelAccentColor: "#2FE081",
  panelTextColor: "#18B93B",
  panelCritTextColor: "#FF0008",
} as const;

export interface WoundBufferEntry { w: number; h: number; data: Uint8ClampedArray; colored: boolean; }

export interface WoundCompositeState {
  skinName: string | null; species: string; sessionKey: string;
  loaded: boolean; loading: boolean; error: string | null;
  canvasWidth: number; canvasHeight: number; centerX: number; centerY: number;
  parts: WoundPartState[]; buffers: Map<string, WoundBufferEntry>;
  dirtyFiles: string[]; canUndo: boolean; canRedo: boolean;
  config: WoundViewConfig | null; configSkinName: string | null;
  channel: WoundCompositeChannel; lockedPart: string | null;
  mirror: boolean; showBoxes: boolean; damage: number; armorMode: boolean;
}

export interface WoundHitInfo {
  partId: string; key: string; baseKey: string; isRight: boolean; lx: number; ly: number; buf: WoundBufferEntry;
}

export interface ResolvedWoundTheme {
  panelColor: string; panelAccentColor: string; panelTextColor: string; panelCritTextColor: string;
  coloredMuscleDamageTint: boolean; speciesLabel: string | null;
}

type Listener = (state: WoundCompositeState) => void;
type PixelShader = (r: number, g: number, b: number, a: number) => [number, number, number, number];
type WoundUiPatch = Partial<
  Pick<WoundCompositeState, "channel" | "lockedPart" | "mirror" | "showBoxes" | "damage" | "armorMode">
>;

const listeners = new Set<Listener>();
let loadSeq = 0;
let configLoadSeq = 0;

const state: WoundCompositeState = {
  skinName: null, species: "", sessionKey: "", loaded: false, loading: false, error: null,
  canvasWidth: 264, canvasHeight: 248, centerX: 132, centerY: 124,
  parts: [], buffers: new Map(), dirtyFiles: [], canUndo: false, canRedo: false,
  config: null, configSkinName: null,
  channel: "middle", lockedPart: null, mirror: true, showBoxes: true, damage: 0, armorMode: false,
};

function notify(): void {
  for (const cb of listeners) cb(state);
  notifyPaintSurfaceState();
}
export function getWoundState(): Readonly<WoundCompositeState> { return state; }
export function subscribeWoundState(cb: Listener): () => void { listeners.add(cb); return () => { listeners.delete(cb); }; }

export function fmtWoundText(key: string, vars?: Record<string, string | number>): string {
  const raw = t(key);
  return vars ? raw.replace(/\{(\w+)\}/g, (_, k: string) => (k in vars ? String(vars[k]) : `{${k}}`)) : raw;
}

export function isWoundViewSelection(
  session: Pick<ReturnType<typeof sessionStore.getState>, "woundCompositeActive" | "selectedCategory">,
): boolean {
  return session.woundCompositeActive || session.selectedCategory === "WoundView";
}

export function setWoundUiState(partial: WoundUiPatch): void {
  let changed = false;
  if (partial.damage !== undefined) {
    const v = Math.max(0, Math.min(100, Math.round(partial.damage)));
    if (v !== state.damage) { state.damage = v; changed = true; }
  }
  for (const key of ["channel", "lockedPart", "mirror", "showBoxes", "armorMode"] as const) {
    const next = partial[key];
    if (next !== undefined && next !== state[key]) {
      (state as unknown as Record<string, unknown>)[key] = next;
      changed = true;
    }
  }
  if (changed) notify();
}

export function setConfigLocal(cfg: WoundViewConfig | null, skinName?: string | null): void {
  state.config = cfg;
  if (skinName !== undefined) state.configSkinName = skinName;
  notify();
}

function applyPatches(patches: WoundBufferPatch[]): void {
  for (const p of patches) {
    // 后端撤销新建独立 `*R` 拆件时下发 0×0 空补丁，需同步删除本地缓冲以恢复镜像回退。
    if (p.width === 0 || p.height === 0 || !p.rgbaB64) {
      state.buffers.delete(p.key);
      continue;
    }
    state.buffers.set(p.key, { w: p.width, h: p.height, data: decodeRgbaB64(p.rgbaB64), colored: p.colored });
  }
}

export function applyResponse(resp: WoundCompositeResponse, replaceAllBuffers = false): void {
  if (replaceAllBuffers || state.sessionKey !== resp.sessionKey) state.buffers.clear();
  const cw = resp.canvasWidth || 264, ch = resp.canvasHeight || 248;
  Object.assign(state, {
    sessionKey: resp.sessionKey, canvasWidth: cw, canvasHeight: ch,
    centerX: resp.centerX || cw * 0.5, centerY: resp.centerY || ch * 0.5,
    parts: resp.parts, dirtyFiles: resp.dirtyFiles, canUndo: resp.canUndo, canRedo: resp.canRedo,
    loaded: true, loading: false, error: null,
  });
  applyPatches(resp.buffers);
  if (state.lockedPart && !state.parts.some((p) => p.id === state.lockedPart)) state.lockedPart = null;
  notify();
}

export function applyEndStroke(res: WoundCompositeEndStrokeResult): void {
  state.canUndo = res.canUndo; state.canRedo = res.canRedo; state.dirtyFiles = res.dirtyFiles;
  notify();
}

export function markCompositeSaved(): void { state.dirtyFiles = []; notify(); }

export async function loadWoundConfigIntoCache(skinRoot: string, skinName: string | null): Promise<WoundViewConfig | null> {
  const seq = ++configLoadSeq;
  if (!skinName) { state.config = null; state.configSkinName = null; notify(); return null; }
  try {
    const cfg = await loadWoundViewConfig(skinRoot, skinName);
    if (seq !== configLoadSeq) return state.config;
    state.config = cfg; state.configSkinName = skinName; notify();
    return cfg;
  } catch (e) {
    console.warn("[woundView] loadWoundViewConfig failed", e);
    if (seq !== configLoadSeq) return state.config;
    state.config = { version: 1, coloredMuscleDamageTint: true }; state.configSkinName = skinName; notify();
    return state.config;
  }
}

export async function loadComposite(
  skinRoot: string,
  opts?: { skinName?: string | null; species?: string; reloadConfig?: boolean },
): Promise<void> {
  const session = sessionStore.getState();
  const skinName = opts?.skinName !== undefined ? opts.skinName : session.currentSkinName;
  const species = (opts?.species !== undefined ? opts.species : session.woundSpecies) || "";
  const seq = ++loadSeq;

  if (!skinName) {
    Object.assign(state, {
      skinName: null, species, sessionKey: "", parts: [], dirtyFiles: [],
      canUndo: false, canRedo: false, loaded: false, loading: false, error: null, config: null, configSkinName: null,
    });
    state.buffers.clear();
    notify();
    return;
  }

  const targetChanged = state.skinName !== skinName || state.species !== species;
  state.skinName = skinName; state.species = species; state.loading = true; state.error = null;
  if (targetChanged) Object.assign(state, { loaded: false, dirtyFiles: [], canUndo: false, canRedo: false });
  notify();
  if (opts?.reloadConfig || state.configSkinName !== skinName) void loadWoundConfigIntoCache(skinRoot, skinName);

  try {
    const resp = await loadWoundComposite(skinRoot, skinName, species || null);
    if (seq === loadSeq) applyResponse(resp, true);
  } catch (err) {
    if (seq !== loadSeq) return;
    state.loading = false; state.error = (err as ApiError)?.message ?? String(err); notify();
  }
}

/** 与后端 `woundComposite.rs::slotTopLeft` 1:1 对齐的逻辑坐标换算。 */
export function slotTopLeft(
  slotCx: number, slotCy: number, w: number, h: number, centerX = state.centerX, centerY = state.centerY,
): [number, number] {
  return [Math.round(centerX + slotCx - w * 0.5), Math.round(centerY + slotCy - h * 0.5)];
}

export function resolvePartBuffer(
  buffers: Map<string, WoundBufferEntry>, baseKey: string, isRight: boolean, mirror: boolean,
): { key: string; buf: WoundBufferEntry | undefined } {
  if (isRight && !mirror) {
    const rKey = `${baseKey}R`;
    return { key: rKey, buf: buffers.get(rKey) ?? buffers.get(baseKey) };
  }
  return { key: baseKey, buf: buffers.get(baseKey) };
}

function partSides(part: WoundPartState): Array<[number, boolean]> {
  return part.paired ? [[part.cx, false], [-part.cx, true]] : [[part.cx, false]];
}

/** 前端本地命中检测（对齐后端 `resolveHit` 优先级：`inCore > opaque > zOrder`），供状态栏与吸管复用。 */
export function hitTestWoundComposite(s: Readonly<WoundCompositeState>, gx: number, gy: number): WoundHitInfo | null {
  if (!s.loaded || s.parts.length === 0) return null;
  if (s.channel === "disfigured" || s.channel === "eyegone") {
    const key = s.channel === "disfigured" ? OVERLAY_DISFIGURED : OVERLAY_EYE_GONE;
    const head = s.parts.find((p) => p.id === "head");
    const buf = s.buffers.get(key);
    if (!head || !buf) return null;
    const [rx, ry] = slotTopLeft(head.cx, head.cy, buf.w, buf.h, s.centerX, s.centerY);
    if (gx < rx || gy < ry || gx >= rx + buf.w || gy >= ry + buf.h) return null;
    return { partId: key, key, baseKey: key, isRight: false, lx: gx - rx, ly: gy - ry, buf };
  }

  let bestRank = -1;
  let best: WoundHitInfo | null = null;
  for (const part of s.parts) {
    if (s.lockedPart && part.id !== s.lockedPart) continue;
    const baseKey = s.channel === "outline" ? part.outName : part.midName;
    for (const [slotCx, isRight] of partSides(part)) {
      const { key, buf } = resolvePartBuffer(s.buffers, baseKey, isRight, s.mirror);
      if (!buf) continue;
      const [rx, ry] = slotTopLeft(slotCx, part.cy, buf.w, buf.h, s.centerX, s.centerY);
      if (gx < rx || gy < ry || gx >= rx + buf.w || gy >= ry + buf.h) continue;
      const lx = isRight ? buf.w - 1 - (gx - rx) : gx - rx;
      const ly = gy - ry;
      const [coreX, coreY] = slotTopLeft(slotCx, part.cy, part.baseW, part.baseH, s.centerX, s.centerY);
      const inCore = gx >= coreX && gy >= coreY && gx < coreX + part.baseW && gy < coreY + part.baseH;
      const alpha = buf.data[(ly * buf.w + lx) * 4 + 3] ?? 0;
      const rank = (inCore ? 4096 : 0) + (alpha > 20 ? 1024 : 0) + (part.zOrder + 256);
      if (rank > bestRank) { bestRank = rank; best = { partId: part.id, key, baseKey, isRight, lx, ly, buf }; }
    }
  }
  return best;
}

export function isValidHexColor(raw?: string | null): boolean {
  return Boolean(raw && /^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(raw.trim()));
}

function pickHex(raw: string | undefined, fallback: string): string {
  return isValidHexColor(raw) ? raw!.trim() : fallback;
}

export function parseHexRgb(hex: string, fallback: [number, number, number]): [number, number, number] {
  const s = hex.trim().replace(/^#/, "");
  if (s.length !== 6 && s.length !== 8) return fallback;
  const n = parseInt(s.slice(0, 6), 16);
  return Number.isNaN(n) ? fallback : [(n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
}

function matchLocaleLabel(locales: Record<string, WoundLocaleEntry> | undefined, lang: Lang): string | null {
  if (!locales) return null;
  const prefix = lang === "zh" ? "zh" : "en";
  for (const [k, entry] of Object.entries(locales)) {
    const kl = k.toLowerCase();
    if (kl === prefix || kl.startsWith(`${prefix}-`) || kl.startsWith(`${prefix}_`)) {
      const lbl = entry?.speciesLabel?.trim();
      if (lbl) return lbl;
    }
  }
  return null;
}

/** 按根配置 -> 物种覆写 -> 语言包顺序解析当前有效终端主题，对齐 Rust `resolveWoundViewTheme`。 */
export function resolveEffectiveWoundTheme(cfg: WoundViewConfig | null, species: string, lang: Lang): ResolvedWoundTheme {
  const sec = species ? cfg?.byCharacter?.[species] : undefined;
  let speciesLabel = matchLocaleLabel(cfg?.locales, lang) ?? (cfg?.speciesLabel?.trim() || null);
  if (sec?.speciesLabel?.trim()) speciesLabel = sec.speciesLabel.trim();
  speciesLabel = matchLocaleLabel(sec?.locales, lang) ?? speciesLabel;

  return {
    panelColor: pickHex(sec?.panelColor, pickHex(cfg?.panelColor, DEFAULT_WOUND_COLORS.panelColor)),
    panelAccentColor: pickHex(sec?.panelAccentColor, pickHex(cfg?.panelAccentColor, DEFAULT_WOUND_COLORS.panelAccentColor)),
    panelTextColor: pickHex(sec?.panelTextColor, pickHex(cfg?.panelTextColor, DEFAULT_WOUND_COLORS.panelTextColor)),
    panelCritTextColor: pickHex(sec?.panelCritTextColor, pickHex(cfg?.panelCritTextColor, DEFAULT_WOUND_COLORS.panelCritTextColor)),
    coloredMuscleDamageTint: typeof sec?.coloredMuscleDamageTint === "boolean"
      ? sec.coloredMuscleDamageTint : (cfg?.coloredMuscleDamageTint ?? true),
    speciesLabel,
  };
}

function blitBuffer(
  out: Uint8ClampedArray, outW: number, outH: number, buf: WoundBufferEntry,
  dstX: number, dstY: number, flipX: boolean, shader: PixelShader,
): void {
  const { w: bw, h: bh, data: src } = buf;
  for (let sy = 0; sy < bh; sy++) {
    const gy = dstY + sy;
    if (gy < 0 || gy >= outH) continue;
    for (let dx = 0; dx < bw; dx++) {
      const gx = dstX + dx;
      if (gx < 0 || gx >= outW) continue;
      const si = (sy * bw + (flipX ? bw - 1 - dx : dx)) * 4;
      const sa0 = src[si + 3];
      if (sa0 === 0) continue;
      const [sr, sg, sb, sa] = shader(src[si], src[si + 1], src[si + 2], sa0);
      if (sa <= 0) continue;
      const di = (gy * outW + gx) * 4;
      const da0 = out[di + 3];
      if (da0 === 0 || sa >= 255) {
        out[di] = sr; out[di + 1] = sg; out[di + 2] = sb; out[di + 3] = Math.min(255, Math.round(sa));
        continue;
      }
      const sA = sa / 255, dA = da0 / 255, outA = sA + dA * (1 - sA), inv = 1 / outA;
      out[di] = Math.round((sr * sA + out[di] * dA * (1 - sA)) * inv);
      out[di + 1] = Math.round((sg * sA + out[di + 1] * dA * (1 - sA)) * inv);
      out[di + 2] = Math.round((sb * sA + out[di + 2] * dA * (1 - sA)) * inv);
      out[di + 3] = Math.round(outA * 255);
    }
  }
}

function mulRgbShader([tr, tg, tb]: [number, number, number]): PixelShader {
  return (r, g, b, a) => [Math.round((r / 255) * tr), Math.round((g / 255) * tg), Math.round((b / 255) * tb), a];
}

function blitSlot(
  out: Uint8ClampedArray, W: number, H: number, s: Readonly<WoundCompositeState>,
  slotCx: number, cy: number, buf: WoundBufferEntry | undefined, isRight: boolean, shader: PixelShader,
): void {
  if (!buf) return;
  const [rx, ry] = slotTopLeft(slotCx, cy, buf.w, buf.h, s.centerX, s.centerY);
  blitBuffer(out, W, H, buf, rx, ry, isRight, shader);
}

function blitHeadOverlay(
  out: Uint8ClampedArray, W: number, H: number, s: Readonly<WoundCompositeState>,
  shader: PixelShader, mirrorGhost: boolean,
): void {
  const head = s.parts.find((p) => p.id === "head");
  const ov = s.buffers.get(s.channel === "disfigured" ? OVERLAY_DISFIGURED : OVERLAY_EYE_GONE);
  if (!head || !ov) return;
  blitSlot(out, W, H, s, head.cx, head.cy, ov, false, shader);
  if (mirrorGhost) {
    blitSlot(out, W, H, s, head.cx, head.cy, ov, true, (r, g, b, a) => {
      const [wr, wg, wb, wa] = shader(r, g, b, a);
      return [wr, wg, wb, wa * 0.42];
    });
  }
}

function forEachSortedSide(
  s: Readonly<WoundCompositeState>,
  cb: (part: WoundPartState, slotCx: number, isRight: boolean, mid?: WoundBufferEntry, outBuf?: WoundBufferEntry) => void,
): void {
  const sorted = [...s.parts].sort((a, b) => a.zOrder - b.zOrder);
  for (const part of sorted) {
    for (const [slotCx, isRight] of partSides(part)) {
      cb(
        part, slotCx, isRight,
        resolvePartBuffer(s.buffers, part.midName, isRight, s.mirror).buf,
        resolvePartBuffer(s.buffers, part.outName, isRight, s.mirror).buf,
      );
    }
  }
}

/** 合成中央直绘画布的编辑态预览像素（通道分离显隐、锁定部位暗化、面部伤痕与失明镜像参考）。 */
export function composeEditImageData(s: Readonly<WoundCompositeState>): ImageData {
  const W = s.canvasWidth || 264, H = s.canvasHeight || 248;
  const out = new Uint8ClampedArray(W * H * 4);
  const isOverlay = s.channel === "disfigured" || s.channel === "eyegone";

  forEachSortedSide(s, (part, slotCx, isRight, mid, outBuf) => {
    const dim = !isOverlay && s.lockedPart && s.lockedPart !== part.id ? 0.24 : 1;
    const midAlpha = s.channel === "outline" ? 0.35 * dim : dim;
    blitSlot(out, W, H, s, slotCx, part.cy, mid, isRight, (r, g, b, a) => [r, g, b, a * midAlpha]);
    const outShader: PixelShader = s.channel === "outline"
      ? (r, g, b, a) => [r, g, b, a * dim]
      : (_r, _g, _b, a) => [120, 200, 255, a * (isOverlay ? 0.32 : 0.44 * dim)];
    blitSlot(out, W, H, s, slotCx, part.cy, outBuf, isRight, outShader);
  });

  if (isOverlay) {
    const wound: PixelShader = (r, g, b, a) => [Math.min(255, Math.round(r * 0.94 + 16)), Math.round(g * 0.22), Math.round(b * 0.26), a];
    blitHeadOverlay(out, W, H, s, wound, s.channel === "eyegone" && s.mirror);
  }
  return new ImageData(out, W, H);
}

/** 合成医疗终端仿真像素，严格对齐 SkinSync 规则（纯白黑底变红、彩色原色叠红、护甲灰蓝与重伤警报框）。 */
export function composeTerminalSimImageData(s: Readonly<WoundCompositeState>, lang: Lang = "zh"): ImageData {
  const W = s.canvasWidth || 264, H = s.canvasHeight || 248;
  const out = new Uint8ClampedArray(W * H * 4);
  const dmg = Math.max(0, Math.min(1, s.damage / 100));
  const theme = resolveEffectiveWoundTheme(s.config, s.species, lang);
  const critRgb = parseHexRgb(theme.panelCritTextColor, [255, 32, 48]);
  const outShader = mulRgbShader(s.damage >= 75 ? critRgb : s.armorMode ? [136, 198, 255] : [255, 255, 255]);
  const whiteMidShader = mulRgbShader(
    s.armorMode
      ? [Math.round(74 + dmg * 20), Math.round(98 - dmg * 16), Math.round(124 - dmg * 22)]
      : [Math.round(16 + dmg * 204), Math.round(20 - dmg * 6), Math.round(18 - dmg * 4)],
  );

  forEachSortedSide(s, (part, slotCx, isRight, midBuf, outBuf) => {
    // 对齐 Unity 层级：`outline` 为父物体在下，`middle` 为子物体在上。
    blitSlot(out, W, H, s, slotCx, part.cy, outBuf, isRight, outShader);
    if (!s.armorMode && midBuf?.colored) {
      const tint = theme.coloredMuscleDamageTint ? dmg * 0.7 : 0;
      blitSlot(out, W, H, s, slotCx, part.cy, midBuf, isRight, (r, g, b, a) => [r, Math.round(g * (1 - tint)), Math.round(b * (1 - tint)), a]);
    } else {
      blitSlot(out, W, H, s, slotCx, part.cy, midBuf, isRight, whiteMidShader);
    }
  });

  if (s.channel === "disfigured" || s.channel === "eyegone") {
    blitHeadOverlay(out, W, H, s, mulRgbShader(critRgb), false);
  }
  return new ImageData(out, W, H);
}
