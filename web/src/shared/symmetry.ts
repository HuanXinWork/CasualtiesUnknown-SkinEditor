// 主画布与医疗组合画布共用的对称绘画纯数学模型、命中检测与 Canvas2D 覆盖层绘制。

export type SymmetryMode = "none" | "x" | "y" | "xy";

export interface SymmetrySpec {
  mode: SymmetryMode;
  axisX2?: number;
  axisY2?: number;
}

export interface SymmetryAxisState {
  mode: SymmetryMode;
  locked: boolean;
  axisX2: number | null;
  axisY2: number | null;
}

export type SymmetryHitKind = "x" | "y" | "xy" | null;

export interface SymmetryTransform {
  width: number;
  height: number;
  /** 画布左上角在目标 Canvas 绘图坐标系（backing store）中的偏移。 */
  originX: number;
  originY: number;
  /** 1 逻辑像素对应的 backing-store 像素数。 */
  scaleX: number;
  scaleY: number;
  /** 线宽/字号缩放基准（通常为 `dpr * clampScale`）。 */
  unitScale: number;
}

export interface SymmetryOverlayOptions extends SymmetryTransform {
  spec: SymmetryAxisState;
  hoverHit?: SymmetryHitKind;
  dragHit?: SymmetryHitKind;
}

export interface SymmetryBrushGhostOptions extends SymmetryTransform {
  cx: number;
  cy: number;
  size: number;
  kind: "rect" | "circle" | "point";
  spec: SymmetrySpec | null | undefined;
  includePrimary?: boolean;
  shouldDrawRect?: (x0: number, y0: number, x1: number, y1: number) => boolean;
  shouldDrawCircle?: (cx: number, cy: number, size: number) => boolean;
  shouldDrawPoint?: (cx: number, cy: number) => boolean;
}

export interface SymmetryGradientPreviewOptions extends SymmetryTransform {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  spec: SymmetrySpec | null | undefined;
}

const VALID_MODES = new Set<SymmetryMode>(["none", "x", "y", "xy"]);
const MODE_CYCLE: readonly SymmetryMode[] = ["none", "x", "y", "xy"];

const COLOR_X = "rgba(236, 72, 153, 0.94)";
const COLOR_X_ACTIVE = "rgba(244, 114, 182, 1)";
const COLOR_X_LOCKED = "rgba(236, 72, 153, 0.65)";
const COLOR_Y = "rgba(245, 158, 11, 0.94)";
const COLOR_Y_ACTIVE = "rgba(251, 191, 36, 1)";
const COLOR_Y_LOCKED = "rgba(245, 158, 11, 0.65)";
const COLOR_HALO = "rgba(0, 0, 0, 0.52)";

export function normalizeSymmetryMode(value: unknown): SymmetryMode {
  return typeof value === "string" && VALID_MODES.has(value as SymmetryMode)
    ? (value as SymmetryMode)
    : "none";
}

export function hasSymmetryX(mode: SymmetryMode): boolean {
  return mode === "x" || mode === "xy";
}

export function hasSymmetryY(mode: SymmetryMode): boolean {
  return mode === "y" || mode === "xy";
}

export function cycleSymmetryMode(mode: SymmetryMode): SymmetryMode {
  const idx = MODE_CYCLE.indexOf(mode);
  return MODE_CYCLE[(idx + 1) % MODE_CYCLE.length];
}

/** 与 Rust `imageOps::resolveAxis2` 对齐：`null/undefined` 时默认居中 `dim`，否则钳位到 `[0, 2 * dim]`。 */
export function resolveAxis2(opt: number | null | undefined, dim: number): number {
  const d = Math.max(0, Math.trunc(dim));
  if (d === 0) return 0;
  if (opt === null || opt === undefined || !Number.isFinite(opt)) return d;
  return Math.max(0, Math.min(d * 2, Math.trunc(opt)));
}

/** 交互拖拽钳位到 `[1, 2 * dim - 1]`，保证至少保留 1 像素可镜像且轴线不会被拖丢出画布。 */
export function clampDraggableAxis2(axis2: number, dim: number): number {
  const d = Math.max(0, Math.trunc(dim));
  if (d === 0) return 0;
  const max = Math.max(1, d * 2 - 1);
  return Math.max(1, Math.min(max, Math.round(axis2)));
}

export function snapAxis2FromPixel(rawPx: number, dim: number): number {
  return clampDraggableAxis2(Math.round(rawPx * 2), dim);
}

export function mirrorCoord(c: number, axis2: number): number {
  return axis2 - 1 - c;
}

export function formatAxisPx(axis2: number): string {
  return (axis2 / 2).toFixed(1);
}

export function buildSymmetrySpec(
  state: Pick<SymmetryAxisState, "mode" | "axisX2" | "axisY2">,
  width: number,
  height: number,
): SymmetrySpec | undefined {
  if (state.mode === "none") return undefined;
  const spec: SymmetrySpec = { mode: state.mode };
  if (hasSymmetryX(state.mode) && state.axisX2 !== null) {
    spec.axisX2 = resolveAxis2(state.axisX2, width);
  }
  if (hasSymmetryY(state.mode) && state.axisY2 !== null) {
    spec.axisY2 = resolveAxis2(state.axisY2, height);
  }
  return spec;
}

function expandAxisCoords(
  coord: number,
  dim: number,
  optAxis: number | null | undefined,
  enabled: boolean,
): number[] {
  const out = [coord];
  if (enabled) {
    const m = mirrorCoord(coord, resolveAxis2(optAxis, dim));
    if (m !== coord) out.push(m);
  }
  return out;
}

export function expandPoints(
  cx: number,
  cy: number,
  width: number,
  height: number,
  spec?: SymmetrySpec | null,
): Array<[number, number]> {
  if (width <= 0 || height <= 0) return [];
  const mode = spec?.mode ?? "none";
  const xs = expandAxisCoords(cx, width, spec?.axisX2, hasSymmetryX(mode));
  const ys = expandAxisCoords(cy, height, spec?.axisY2, hasSymmetryY(mode));
  const out: Array<[number, number]> = [];
  for (const y of ys) {
    if (y < 0 || y >= height) continue;
    for (const x of xs) {
      if (x < 0 || x >= width) continue;
      out.push([x, y]);
    }
  }
  return out;
}

/** 展开去重但不裁剪的笔刷中心点，供柔边/区块圆形虚影在贴边时保持对称。 */
export function expandStampCenters(
  cx: number,
  cy: number,
  width: number,
  height: number,
  spec?: SymmetrySpec | null,
): Array<[number, number]> {
  if (width <= 0 || height <= 0) return [];
  const mode = spec?.mode ?? "none";
  const xs = expandAxisCoords(cx, width, spec?.axisX2, hasSymmetryX(mode));
  const ys = expandAxisCoords(cy, height, spec?.axisY2, hasSymmetryY(mode));
  const out: Array<[number, number]> = [];
  for (const y of ys) {
    for (const x of xs) {
      out.push([x, y]);
    }
  }
  return out;
}

function expandAxisRanges(
  center: number,
  size: number,
  dim: number,
  optAxis: number | null | undefined,
  enabled: boolean,
): Array<[number, number]> {
  const half = Math.floor(size / 2);
  const r0 = center - half;
  const r1 = r0 + size;
  const out: Array<[number, number]> = [[r0, r1]];
  if (enabled) {
    const ax2 = resolveAxis2(optAxis, dim);
    // 先镜像未裁剪半开区间，与 Rust 端保持 0px 偏差。
    const mr0 = ax2 - r1;
    const mr1 = ax2 - r0;
    if (mr0 !== r0 || mr1 !== r1) out.push([mr0, mr1]);
  }
  return out;
}

export function expandBrushRectsUnclipped(
  width: number,
  height: number,
  cx: number,
  cy: number,
  size: number,
  spec?: SymmetrySpec | null,
): Array<[number, number, number, number]> {
  if (width <= 0 || height <= 0) return [];
  const s = Math.max(1, Math.min(32, Math.trunc(size)));
  const mode = spec?.mode ?? "none";
  const xRanges = expandAxisRanges(cx, s, width, spec?.axisX2, hasSymmetryX(mode));
  const yRanges = expandAxisRanges(cy, s, height, spec?.axisY2, hasSymmetryY(mode));
  const out: Array<[number, number, number, number]> = [];
  for (const [ry0, ry1] of yRanges) {
    for (const [rx0, rx1] of xRanges) {
      out.push([rx0, ry0, rx1, ry1]);
    }
  }
  return out;
}

export function expandBrushRects(
  width: number,
  height: number,
  cx: number,
  cy: number,
  size: number,
  spec?: SymmetrySpec | null,
): Array<[number, number, number, number]> {
  const raw = expandBrushRectsUnclipped(width, height, cx, cy, size, spec);
  const out: Array<[number, number, number, number]> = [];
  for (const [rx0, ry0, rx1, ry1] of raw) {
    const cx0 = Math.max(0, Math.min(width, rx0));
    const cy0 = Math.max(0, Math.min(height, ry0));
    const cx1 = Math.max(0, Math.min(width, rx1));
    const cy1 = Math.max(0, Math.min(height, ry1));
    if (cx0 >= cx1 || cy0 >= cy1) continue;
    if (!out.some((r) => r[0] === cx0 && r[1] === cy0 && r[2] === cx1 && r[3] === cy1)) {
      out.push([cx0, cy0, cx1, cy1]);
    }
  }
  return out;
}

/** 命中检测：手柄热区 12px，轴线细热区 4px，XY 交点 10px；锁轴或关闭时完全穿透返回 `null`。 */
export function hitTestSymmetryAxis(
  localX: number,
  localY: number,
  cssW: number,
  cssH: number,
  width: number,
  height: number,
  spec: SymmetryAxisState,
): SymmetryHitKind {
  if (spec.mode === "none" || spec.locked || width <= 0 || height <= 0 || cssW <= 0 || cssH <= 0) {
    return null;
  }
  const showX = hasSymmetryX(spec.mode);
  const showY = hasSymmetryY(spec.mode);
  const axCss = (resolveAxis2(spec.axisX2, width) * 0.5 / width) * cssW;
  const ayCss = (resolveAxis2(spec.axisY2, height) * 0.5 / height) * cssH;

  const HANDLE_R = 12;
  const LINE_R = 4;

  if (showX && showY && Math.hypot(localX - axCss, localY - ayCss) <= 10) {
    return "xy";
  }

  const nearXHandle =
    showX &&
    Math.abs(localX - axCss) <= HANDLE_R &&
    (Math.abs(localY) <= HANDLE_R || Math.abs(localY - cssH) <= HANDLE_R);
  const nearYHandle =
    showY &&
    Math.abs(localY - ayCss) <= HANDLE_R &&
    (Math.abs(localX) <= HANDLE_R || Math.abs(localX - cssW) <= HANDLE_R);
  if (nearXHandle && nearYHandle) return "xy";
  if (nearXHandle) return "x";
  if (nearYHandle) return "y";

  const insideX = localX >= -LINE_R && localX <= cssW + LINE_R;
  const insideY = localY >= -LINE_R && localY <= cssH + LINE_R;
  const nearXLine = showX && insideY && Math.abs(localX - axCss) <= LINE_R;
  const nearYLine = showY && insideX && Math.abs(localY - ayCss) <= LINE_R;
  if (nearXLine && nearYLine) return "xy";
  if (nearXLine) return "x";
  if (nearYLine) return "y";
  return null;
}

export function cursorForSymmetryHit(hit: SymmetryHitKind): string | null {
  if (hit === "x") return "ew-resize";
  if (hit === "y") return "ns-resize";
  if (hit === "xy") return "move";
  return null;
}

function drawBadge(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  text: string,
  fill: string,
  unit: number,
  bounds: { x0: number; y0: number; x1: number; y1: number },
): void {
  const fontPx = Math.max(9, Math.round(10 * unit));
  ctx.save();
  ctx.font = `600 ${fontPx}px ui-monospace, Consolas, monospace`;
  const padX = Math.max(3, Math.round(4 * unit));
  const boxH = Math.max(13, Math.round(14 * unit));
  const boxW = Math.ceil(ctx.measureText(text).width) + padX * 2;
  const bx = Math.max(bounds.x0 + 2, Math.min(bounds.x1 - boxW - 2, x - boxW / 2));
  const by = Math.max(bounds.y0 + 2, Math.min(bounds.y1 - boxH - 2, y - boxH / 2));
  ctx.fillStyle = fill;
  ctx.strokeStyle = "rgba(0, 0, 0, 0.55)";
  ctx.lineWidth = Math.max(1, unit * 0.9);
  ctx.beginPath();
  ctx.rect(bx, by, boxW, boxH);
  ctx.fill();
  ctx.stroke();
  ctx.fillStyle = "#ffffff";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, bx + boxW / 2, by + boxH / 2 + 0.5 * unit);
  ctx.restore();
}

/** 绘制高 DPI 双描边对称轴（洋红 X / 琥珀 Y，与青色 Pivot 明确区分）、可拖拽边缘手柄与坐标浮标。 */
export function drawSymmetryOverlay(
  ctx: CanvasRenderingContext2D,
  opts: SymmetryOverlayOptions,
): void {
  const { width, height, originX, originY, scaleX, scaleY, unitScale, spec, hoverHit, dragHit } =
    opts;
  if (spec.mode === "none" || width <= 0 || height <= 0) return;

  const showX = hasSymmetryX(spec.mode);
  const showY = hasSymmetryY(spec.mode);
  const ax2 = resolveAxis2(spec.axisX2, width);
  const ay2 = resolveAxis2(spec.axisY2, height);
  const pxX = Math.floor(originX + (ax2 * 0.5) * scaleX) + 0.5;
  const pxY = Math.floor(originY + (ay2 * 0.5) * scaleY) + 0.5;
  const endX = originX + width * scaleX;
  const endY = originY + height * scaleY;
  const active = dragHit ?? hoverHit ?? null;
  const dash = spec.locked
    ? [Math.max(2, Math.round(2 * unitScale)), Math.max(3, Math.round(4 * unitScale))]
    : [Math.max(4, Math.round(6 * unitScale)), Math.max(3, Math.round(4 * unitScale))];

  const strokeAxis = (
    x0: number,
    y0: number,
    x1: number,
    y1: number,
    color: string,
    emphasize: boolean,
  ): void => {
    const coreW = Math.max(1.2, unitScale * (emphasize ? 2.1 : 1.35));
    ctx.save();
    ctx.setLineDash(dash);
    ctx.strokeStyle = COLOR_HALO;
    ctx.lineWidth = coreW + Math.max(1.5, unitScale * 1.4);
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.lineTo(x1, y1);
    ctx.stroke();

    ctx.strokeStyle = color;
    ctx.lineWidth = coreW;
    ctx.beginPath();
    ctx.moveTo(x0, y0);
    ctx.lineTo(x1, y1);
    ctx.stroke();
    ctx.restore();
  };

  const bounds = { x0: originX, y0: originY, x1: endX, y1: endY };

  if (showX) {
    const hotX = !spec.locked && (active === "x" || active === "xy");
    const col = spec.locked ? COLOR_X_LOCKED : hotX ? COLOR_X_ACTIVE : COLOR_X;
    strokeAxis(pxX, originY, pxX, endY, col, hotX);
    if (!spec.locked && endY - originY >= 24 * unitScale) {
      const tagH = Math.round(7 * unitScale);
      drawBadge(ctx, pxX, originY + tagH + 2, "X", hotX ? "#be185d" : "rgba(157,23,77,0.92)", unitScale, bounds);
    }
  }

  if (showY) {
    const hotY = !spec.locked && (active === "y" || active === "xy");
    const col = spec.locked ? COLOR_Y_LOCKED : hotY ? COLOR_Y_ACTIVE : COLOR_Y;
    strokeAxis(originX, pxY, endX, pxY, col, hotY);
    if (!spec.locked && endX - originX >= 24 * unitScale) {
      const tagW = Math.round(9 * unitScale);
      drawBadge(ctx, originX + tagW + 2, pxY, "Y", hotY ? "#b45309" : "rgba(146,64,14,0.92)", unitScale, bounds);
    }
  }

  if (showX && showY) {
    const hotXY = !spec.locked && active === "xy";
    const r = Math.max(3.5, Math.round((hotXY ? 5.5 : 4) * unitScale));
    ctx.save();
    ctx.translate(pxX, pxY);
    ctx.beginPath();
    ctx.moveTo(0, -r);
    ctx.lineTo(r, 0);
    ctx.lineTo(0, r);
    ctx.lineTo(-r, 0);
    ctx.closePath();
    ctx.fillStyle = spec.locked ? "rgba(100, 116, 139, 0.85)" : hotXY ? "#ffffff" : "#f43f5e";
    ctx.strokeStyle = "rgba(0, 0, 0, 0.7)";
    ctx.lineWidth = Math.max(1.2, unitScale);
    ctx.fill();
    ctx.stroke();
    ctx.restore();
  }

  if (dragHit) {
    const label =
      dragHit === "x"
        ? `X ${formatAxisPx(ax2)}`
        : dragHit === "y"
          ? `Y ${formatAxisPx(ay2)}`
          : `${formatAxisPx(ax2)}, ${formatAxisPx(ay2)}`;
    const tipX = dragHit === "y" ? (originX + endX) * 0.5 : pxX + 26 * unitScale;
    const tipY = dragHit === "x" ? originY + 26 * unitScale : pxY - 14 * unitScale;
    drawBadge(ctx, tipX, tipY, label, "rgba(15, 23, 42, 0.9)", unitScale, bounds);
  }
}

/** 按原始主矩形过滤镜像虚影，避免主侧越界被裁剪后误跳过唯一留下的镜像侧。 */
export function expandGhostRects(
  width: number,
  height: number,
  cx: number,
  cy: number,
  size: number,
  spec: SymmetrySpec | null | undefined,
  includePrimary = false,
): Array<[number, number, number, number]> {
  const s = Math.max(1, Math.min(32, Math.trunc(size)));
  const half = Math.floor(s / 2);
  const px0 = cx - half;
  const py0 = cy - half;
  const px1 = px0 + s;
  const py1 = py0 + s;
  return expandBrushRectsUnclipped(width, height, cx, cy, s, spec).filter(
    ([x0, y0, x1, y1]) => includePrimary || x0 !== px0 || y0 !== py0 || x1 !== px1 || y1 !== py1,
  );
}

/** 按原始 `(cx, cy)` 过滤镜像圆心，避免依赖数组下标 `0`。 */
export function expandGhostCenters(
  cx: number,
  cy: number,
  width: number,
  height: number,
  spec: SymmetrySpec | null | undefined,
  includePrimary = false,
): Array<[number, number]> {
  return expandStampCenters(cx, cy, width, height, spec).filter(
    ([sx, sy]) => includePrimary || sx !== cx || sy !== cy,
  );
}

/** 按原始 `(cx, cy)` 过滤裁剪后镜像点，确保指针落在画布外留白区时仍保留画布内镜像点。 */
export function expandGhostPoints(
  cx: number,
  cy: number,
  width: number,
  height: number,
  spec: SymmetrySpec | null | undefined,
  includePrimary = false,
): Array<[number, number]> {
  return expandPoints(cx, cy, width, height, spec).filter(
    ([sx, sy]) => includePrimary || sx !== cx || sy !== cy,
  );
}

/** 绘制悬停镜像笔刷虚影（方形使用未裁剪精确半开区间，圆形/点使用像素中心镜像）。 */
export function drawSymmetryBrushGhosts(
  ctx: CanvasRenderingContext2D,
  opts: SymmetryBrushGhostOptions,
): void {
  const { width, height, originX, originY, scaleX, scaleY, unitScale, cx, cy, size, kind, spec } =
    opts;
  if (!spec || spec.mode === "none" || width <= 0 || height <= 0) return;
  const includePrimary = opts.includePrimary === true;
  const dash = [Math.max(2, Math.round(3 * unitScale)), Math.max(2, Math.round(2 * unitScale))];
  const strokeGhost = (drawPath: () => void): void => {
    ctx.save();
    ctx.setLineDash(dash);
    ctx.strokeStyle = "rgba(0, 0, 0, 0.45)";
    ctx.lineWidth = Math.max(1.6, unitScale * 1.8);
    drawPath();
    ctx.strokeStyle = "rgba(236, 72, 153, 0.9)";
    ctx.lineWidth = Math.max(1, unitScale);
    drawPath();
    ctx.restore();
  };

  if (kind === "rect") {
    const rects = expandGhostRects(width, height, cx, cy, size, spec, includePrimary);
    for (const [x0, y0, x1, y1] of rects) {
      if (opts.shouldDrawRect && !opts.shouldDrawRect(x0, y0, x1, y1)) continue;
      const rx = originX + x0 * scaleX + 0.5;
      const ry = originY + y0 * scaleY + 0.5;
      const rw = Math.max(1, (x1 - x0) * scaleX - 1);
      const rh = Math.max(1, (y1 - y0) * scaleY - 1);
      strokeGhost(() => ctx.strokeRect(rx, ry, rw, rh));
    }
    return;
  }

  if (kind === "circle") {
    const clamped = Math.max(1, Math.min(32, size));
    const centers = expandGhostCenters(cx, cy, width, height, spec, includePrimary);
    const r = clamped * 0.5 * ((scaleX + scaleY) * 0.5);
    for (const [sx, sy] of centers) {
      if (opts.shouldDrawCircle && !opts.shouldDrawCircle(sx, sy, clamped)) continue;
      const gx = originX + (sx + 0.5) * scaleX;
      const gy = originY + (sy + 0.5) * scaleY;
      strokeGhost(() => {
        ctx.beginPath();
        ctx.arc(gx, gy, r, 0, Math.PI * 2);
        ctx.stroke();
      });
    }
    return;
  }

  const pts = expandGhostPoints(cx, cy, width, height, spec, includePrimary);
  for (const [sx, sy] of pts) {
    if (opts.shouldDrawPoint && !opts.shouldDrawPoint(sx, sy)) continue;
    const gx = originX + (sx + 0.5) * scaleX;
    const gy = originY + (sy + 0.5) * scaleY;
    const arm = Math.max(4, Math.round(5 * unitScale));
    strokeGhost(() => {
      ctx.beginPath();
      ctx.moveTo(gx - arm, gy);
      ctx.lineTo(gx + arm, gy);
      ctx.moveTo(gx, gy - arm);
      ctx.lineTo(gx, gy + arm);
      ctx.stroke();
    });
  }
}

/** 绘制渐变拖拽时的主向量与对称参考向量预览。 */
export function drawSymmetryGradientPreview(
  ctx: CanvasRenderingContext2D,
  opts: SymmetryGradientPreviewOptions,
): void {
  const { width, height, originX, originY, scaleX, scaleY, unitScale, x0, y0, x1, y1, spec } = opts;
  if (width <= 0 || height <= 0) return;
  const mode = spec?.mode ?? "none";
  const xs: Array<[number, number]> = [[x0, x1]];
  if (hasSymmetryX(mode)) {
    const ax2 = resolveAxis2(spec?.axisX2, width);
    const mx0 = mirrorCoord(x0, ax2);
    const mx1 = mirrorCoord(x1, ax2);
    if (mx0 !== x0 || mx1 !== x1) xs.push([mx0, mx1]);
  }
  const ys: Array<[number, number]> = [[y0, y1]];
  if (hasSymmetryY(mode)) {
    const ay2 = resolveAxis2(spec?.axisY2, height);
    const my0 = mirrorCoord(y0, ay2);
    const my1 = mirrorCoord(y1, ay2);
    if (my0 !== y0 || my1 !== y1) ys.push([my0, my1]);
  }

  const vectors: Array<[number, number, number, number, boolean]> = [];
  for (let yi = 0; yi < ys.length; yi++) {
    for (let xi = 0; xi < xs.length; xi++) {
      vectors.push([xs[xi][0], ys[yi][0], xs[xi][1], ys[yi][1], xi === 0 && yi === 0]);
    }
  }

  const r = Math.max(3, Math.round(3.5 * unitScale));
  for (const [vx0, vy0, vx1, vy1, isPrimary] of vectors) {
    const sx = originX + (vx0 + 0.5) * scaleX;
    const sy = originY + (vy0 + 0.5) * scaleY;
    const ex = originX + (vx1 + 0.5) * scaleX;
    const ey = originY + (vy1 + 0.5) * scaleY;
    ctx.save();
    if (!isPrimary) {
      ctx.setLineDash([Math.max(3, Math.round(4 * unitScale)), Math.max(2, Math.round(3 * unitScale))]);
    }
    ctx.strokeStyle = "rgba(0, 0, 0, 0.55)";
    ctx.lineWidth = Math.max(2, unitScale * 2.4);
    ctx.beginPath();
    ctx.moveTo(sx, sy);
    ctx.lineTo(ex, ey);
    ctx.stroke();

    ctx.strokeStyle = isPrimary ? "#38bdf8" : "rgba(236, 72, 153, 0.9)";
    ctx.lineWidth = Math.max(1.2, unitScale * 1.3);
    ctx.beginPath();
    ctx.moveTo(sx, sy);
    ctx.lineTo(ex, ey);
    ctx.stroke();

    ctx.setLineDash([]);
    ctx.fillStyle = isPrimary ? "#38bdf8" : "rgba(236, 72, 153, 0.9)";
    ctx.beginPath();
    ctx.arc(sx, sy, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "rgba(0, 0, 0, 0.7)";
    ctx.lineWidth = Math.max(1, unitScale);
    ctx.stroke();

    ctx.fillStyle = "#ffffff";
    ctx.beginPath();
    ctx.arc(ex, ey, r * 0.8, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    ctx.restore();
  }
}
