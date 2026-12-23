import type { Attachment } from "svelte/attachments";
import { place, type Placement } from "./position";

let bubble: HTMLElement | undefined;
let owner: Element | undefined;
let timer: ReturnType<typeof setTimeout> | undefined;

function show(target: Element, text: string, placement: Placement) {
  // Inside a modal dialog the bubble has to be a descendant, otherwise it renders behind the dialog.
  const host = target.closest("dialog") ?? document.body;
  bubble ??= Object.assign(document.createElement("div"), { className: "ui-tooltip" });
  bubble.setAttribute("popover", "manual");
  bubble.setAttribute("aria-hidden", "true");
  bubble.textContent = text;
  if (bubble.parentElement !== host) host.append(bubble);
  bubble.showPopover();
  owner = target;
  place(target.getBoundingClientRect(), bubble, placement);
}

function hide(target?: Element) {
  clearTimeout(timer);
  if (!bubble || (target && owner !== target)) return;
  if (bubble.isConnected) bubble.hidePopover();
  owner = undefined;
}

/**
 * `<button {@attach tooltip("Copy link")}>`. Shows on hover and keyboard focus. The text is a visual aid
 * only, so give the element its own accessible name.
 */
export function tooltip(text: string | undefined, placement: Placement = "top"): Attachment {
  return (node) => {
    if (!text) return;
    const enter = () => {
      clearTimeout(timer);
      timer = setTimeout(() => show(node, text, placement), 350);
    };
    const focus = () => {
      if (node.matches(":focus-visible")) show(node, text, placement);
    };
    const leave = () => hide(node);
    const key = (event: Event) => {
      if ((event as KeyboardEvent).key === "Escape") hide(node);
    };
    const events: [string, EventListener][] = [
      ["pointerenter", enter],
      ["focus", focus],
      ["pointerleave", leave],
      ["blur", leave],
      ["pointerdown", leave],
      ["keydown", key],
    ];
    for (const [name, handler] of events) node.addEventListener(name, handler);
    return () => {
      for (const [name, handler] of events) node.removeEventListener(name, handler);
      clearTimeout(timer);
      hide(node);
    };
  };
}
