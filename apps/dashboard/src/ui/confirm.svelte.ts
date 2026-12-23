export interface ConfirmOptions {
  title: string;
  message: string;
  /** Names the action, e.g. "Delete monitor". */
  confirmLabel: string;
  danger?: boolean;
  /** The user must type this text first; for actions that destroy a lot of data. */
  typeToConfirm?: string;
}

export const pendingConfirm = $state<{ current?: ConfirmOptions & { resolve: (ok: boolean) => void } }>({});

/** `if (await confirm({...})) …`. Needs `<ConfirmHost />` once in the app. */
export function confirm(options: ConfirmOptions): Promise<boolean> {
  pendingConfirm.current?.resolve(false);
  return new Promise((resolve) => {
    pendingConfirm.current = { ...options, resolve };
  });
}
