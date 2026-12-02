// 底部医疗面板部位锁定条与手动扩边控制栏（挂于 #app-bottom-layers，仅组合编辑态显示）。

import { woundCompositeExpandPart, type ApiError, type WoundPartState } from "../apiClient";
import { sessionStore } from "../stateStore";
import { requestSwitchPart } from "../partPanel/partSwitchGuard";
import { subscribeLang, t } from "../i18n";
import { showToast } from "../toast";
import {
  applyResponse,
  fmtWoundText,
  getWoundState,
  OVERLAY_DISFIGURED,
  OVERLAY_EYE_GONE,
  setWoundUiState,
  subscribeWoundState,
} from "./sharedCache";

function partDisplayName(partId: string): string {
  return t(`woundView.part.${partId}`);
}

function isPartDirty(part: WoundPartState, dirtyFiles: string[]): boolean {
  const keys = part.paired
    ? [part.midName, part.outName, `${part.midName}R`, `${part.outName}R`]
    : [part.midName, part.outName];
  return keys.some((k) => dirtyFiles.includes(k));
}

export function mountWoundLimbStrip(container: HTMLElement, skinRoot: string): () => void {
  const root = document.createElement("div");
  root.className = "wound-limb-strip";
  root.style.cssText =
    "display:none;flex:1;min-height:0;width:100%;height:100%;flex-direction:column;gap:8px;" +
    "padding:8px 10px;box-sizing:border-box;overflow:hidden;font-size:12px;";

  const chipsWrap = document.createElement("div");
  chipsWrap.style.cssText =
    "flex:1;min-height:0;display:flex;flex-wrap:wrap;align-content:flex-start;gap:6px;overflow-y:auto;";

  const footerRow = document.createElement("div");
  footerRow.style.cssText =
    "flex:none;display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;" +
    "padding-top:6px;border-top:1px solid rgba(var(--border-rgb),var(--border-opacity));";

  const hintEl = document.createElement("span");
  hintEl.style.cssText = "font-size:11px;opacity:0.72;flex:1;min-width:160px;";

  const openSingleBtn = document.createElement("button");
  openSingleBtn.type = "button";
  openSingleBtn.className = "btn";
  openSingleBtn.style.cssText = "padding:3px 9px;font-size:11px;flex:none;";

  footerRow.append(hintEl, openSingleBtn);
  root.append(chipsWrap, footerRow);
  container.appendChild(root);

  let busyPartId: string | null = null;

  function syncVisible(): boolean {
    const active = sessionStore.getState().woundCompositeActive;
    root.style.display = active ? "flex" : "none";
    return active;
  }

  function handleExpandClick(part: WoundPartState): void {
    const s = getWoundState();
    if (!s.skinName || busyPartId !== null) return;
    const nextExpand = !part.expanded;
    busyPartId = part.id;
    render();
    void woundCompositeExpandPart(skinRoot, s.skinName, s.species || null, part.id, nextExpand)
      .then((resp) => {
        applyResponse(resp);
        const updated = resp.parts.find((p) => p.id === part.id);
        const sizeStr = updated ? `${updated.width}×${updated.height}` : "";
        showToast(
          fmtWoundText("woundView.limb.expandedToast", {
            part: partDisplayName(part.id),
            size: sizeStr,
          }),
          "info",
        );
      })
      .catch((err: ApiError) => {
        showToast(err?.message ?? String(err), "error");
      })
      .finally(() => {
        busyPartId = null;
        render();
      });
  }

  function handleOpenSingle(): void {
    const s = getWoundState();
    const session = sessionStore.getState();
    if (!session.currentSkinName) return;

    let stem = "headMiddle";
    if (s.channel === "disfigured") {
      stem = OVERLAY_DISFIGURED;
    } else if (s.channel === "eyegone") {
      stem = OVERLAY_EYE_GONE;
    } else {
      const targetId = s.lockedPart ?? "head";
      const part = s.parts.find((p) => p.id === targetId) ?? s.parts[0];
      if (part) {
        stem = s.channel === "outline" ? part.outName : part.midName;
      }
    }
    const speciesPrefix = session.woundSpecies.trim();
    const partName = speciesPrefix ? `${speciesPrefix}/${stem}` : stem;
    requestSwitchPart(skinRoot, { category: "WoundView", partName });
  }

  openSingleBtn.addEventListener("click", handleOpenSingle);

  function buildAllChip(selected: boolean): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = selected ? "btn btn-primary" : "btn";
    btn.style.cssText =
      "display:inline-flex;align-items:center;gap:4px;padding:4px 9px;font-size:12px;" +
      "border-color:rgba(var(--border-rgb),0.36);";
    btn.textContent = t("woundView.limb.all");
    btn.addEventListener("click", () => setWoundUiState({ lockedPart: null }));
    return btn;
  }

  function buildPartChip(part: WoundPartState, selected: boolean, dirty: boolean): HTMLElement {
    const wrap = document.createElement("div");
    wrap.style.cssText =
      "display:inline-flex;align-items:center;border-radius:var(--radius-button);overflow:hidden;" +
      `border:1px solid ${selected ? "var(--primary)" : "rgba(var(--border-rgb),0.28)"};` +
      `background:${selected ? "var(--primary)" : "var(--background)"};` +
      `color:${selected ? "var(--on-primary)" : "var(--on-background)"};`;

    const mainBtn = document.createElement("button");
    mainBtn.type = "button";
    mainBtn.style.cssText =
      "display:inline-flex;align-items:center;gap:5px;padding:4px 8px;border:none;background:transparent;" +
      "color:inherit;font:inherit;cursor:pointer;line-height:1.2;";

    const nameSpan = document.createElement("span");
    nameSpan.textContent = partDisplayName(part.id);

    const sizeSpan = document.createElement("span");
    sizeSpan.className = "mono";
    sizeSpan.style.cssText = "font-size:10px;opacity:0.74;";
    sizeSpan.textContent = `${part.width}×${part.height}`;

    mainBtn.append(nameSpan, sizeSpan);
    if (dirty) {
      const dot = document.createElement("span");
      dot.style.cssText = "width:5px;height:5px;border-radius:50%;background:var(--warn-color);flex:none;";
      mainBtn.appendChild(dot);
    }
    mainBtn.addEventListener("click", () => {
      const curLocked = getWoundState().lockedPart;
      setWoundUiState({ lockedPart: curLocked === part.id ? null : part.id });
    });
    wrap.appendChild(mainBtn);

    if (part.expandW !== null && part.expandH !== null) {
      const expBtn = document.createElement("button");
      expBtn.type = "button";
      expBtn.disabled = busyPartId !== null;
      expBtn.textContent = part.expanded ? t("woundView.limb.expanded") : t("woundView.limb.expand");
      const targetSize = part.expanded
        ? `${part.baseW}×${part.baseH}`
        : `${part.expandW}×${part.expandH}`;
      expBtn.title = fmtWoundText(
        part.expanded ? "woundView.limb.shrinkTip" : "woundView.limb.expandTip",
        { size: targetSize },
      );
      expBtn.style.cssText =
        "padding:4px 6px;border:none;border-left:1px solid rgba(var(--border-rgb),0.22);" +
        "font-size:10px;font-weight:600;cursor:pointer;line-height:1.2;" +
        (part.expanded
          ? "background:var(--info-color);color:#ffffff;"
          : selected
            ? "background:rgba(255,255,255,0.16);color:inherit;"
            : "background:rgba(var(--border-rgb),0.07);color:inherit;");
      expBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        handleExpandClick(part);
      });
      wrap.appendChild(expBtn);
    }
    return wrap;
  }

  function render(): void {
    hintEl.textContent = t("woundView.limb.hint");
    openSingleBtn.textContent = t("woundView.limb.openSingleBtn");
    const active = syncVisible();
    if (!active) return;

    const s = getWoundState();
    openSingleBtn.disabled = !sessionStore.getState().currentSkinName;
    chipsWrap.innerHTML = "";
    chipsWrap.appendChild(buildAllChip(s.lockedPart === null));
    for (const part of s.parts) {
      const selected = s.lockedPart === part.id;
      const dirty = isPartDirty(part, s.dirtyFiles);
      chipsWrap.appendChild(buildPartChip(part, selected, dirty));
    }
  }

  render();
  const unsubWound = subscribeWoundState(render);
  const unsubSession = sessionStore.subscribe(() => render());
  const unsubLang = subscribeLang(() => render());

  return () => {
    unsubWound();
    unsubSession();
    unsubLang();
    root.remove();
  };
}
