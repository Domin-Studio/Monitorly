export type Placement = "bottom-start" | "bottom-end" | "bottom" | "top" | "right";

/** Places `floating` (position: fixed) next to `anchor`, flipping and shifting to stay on screen. */
export function place(anchor: DOMRect, floating: HTMLElement, placement: Placement, gap = 6): void {
  const { offsetWidth: w, offsetHeight: h } = floating;
  const vw = document.documentElement.clientWidth;
  const vh = document.documentElement.clientHeight;
  const margin = 8;
  let top: number;
  let left: number;
  if (placement === "right") {
    top = anchor.top + anchor.height / 2 - h / 2;
    left = anchor.right + gap;
    if (left + w > vw - margin) left = anchor.left - w - gap;
  } else {
    const below = anchor.bottom + gap;
    const above = anchor.top - h - gap;
    const fitsBelow = below + h <= vh - margin;
    const fitsAbove = above >= margin;
    top =
      placement === "top"
        ? fitsAbove || !fitsBelow
          ? above
          : below
        : fitsBelow || !fitsAbove
          ? below
          : above;
    if (placement === "bottom-start") left = anchor.left;
    else if (placement === "bottom-end") left = anchor.right - w;
    else left = anchor.left + anchor.width / 2 - w / 2;
  }
  floating.style.left = `${Math.round(Math.max(margin, Math.min(left, vw - w - margin)))}px`;
  floating.style.top = `${Math.round(Math.max(margin, Math.min(top, vh - h - margin)))}px`;
}
