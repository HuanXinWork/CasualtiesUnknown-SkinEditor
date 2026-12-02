// 通用可绘制表面注册表：统一工具栏、快捷键、自动保存、切换守卫与关窗守卫对自定义画布的路由。

export interface PaintSurfaceHandler {
  id: string;
  isActive: () => boolean;
  isDirty: () => boolean;
  getDirtyLabel?: () => string;
  canUndo?: () => boolean;
  canRedo?: () => boolean;
  undo: () => Promise<void>;
  redo: () => Promise<void>;
  save: () => Promise<void>;
  discard: () => Promise<void>;
}

const surfaces = new Map<string, PaintSurfaceHandler>();
const stateListeners = new Set<() => void>();

export function notifyPaintSurfaceState(): void {
  for (const cb of stateListeners) cb();
}

export function subscribePaintSurfaceState(cb: () => void): () => void {
  stateListeners.add(cb);
  return () => {
    stateListeners.delete(cb);
  };
}

/** 注册可绘制表面，返回注销函数；注销时校验实例引用以防旧组件误删新注册项。 */
export function registerPaintSurface(handler: PaintSurfaceHandler): () => void {
  surfaces.set(handler.id, handler);
  notifyPaintSurfaceState();
  return () => {
    if (surfaces.get(handler.id) === handler) {
      surfaces.delete(handler.id);
      notifyPaintSurfaceState();
    }
  };
}

export function getActivePaintSurface(): PaintSurfaceHandler | null {
  for (const surface of surfaces.values()) {
    if (surface.isActive()) return surface;
  }
  return null;
}

export function getDirtyPaintSurfaces(): PaintSurfaceHandler[] {
  const dirty: PaintSurfaceHandler[] = [];
  for (const surface of surfaces.values()) {
    if (surface.isDirty()) dirty.push(surface);
  }
  return dirty;
}
