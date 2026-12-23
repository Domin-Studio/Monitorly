export interface ToastItem {
  id: number;
  kind: "success" | "error" | "info";
  message: string;
  action?: { label: string; run: () => void };
}

export const toasts = $state<ToastItem[]>([]);
let next = 1;

export function dismissToast(id: number) {
  const index = toasts.findIndex((t) => t.id === id);
  if (index >= 0) toasts.splice(index, 1);
}

function push(kind: ToastItem["kind"], message: string, action?: ToastItem["action"]) {
  const id = next++;
  toasts.push({ id, kind, message, action });
  if (toasts.length > 4) toasts.shift();
  // Errors stay until dismissed or displaced: they often need to be read twice.
  if (kind !== "error") setTimeout(() => dismissToast(id), action ? 8000 : 4500);
}

export const toast = {
  success: (message: string, action?: ToastItem["action"]) => push("success", message, action),
  info: (message: string, action?: ToastItem["action"]) => push("info", message, action),
  /** Accepts a caught value; anything with a message works. */
  error: (error: unknown) =>
    push("error", typeof error === "string" ? error : ((error as Error)?.message ?? "Something went wrong.")),
};
