import { onDestroy, tick } from "svelte";
import { confirm } from "../ui/confirm.svelte";
import { route } from "./location.svelte";

/** Asks before leaving a form whose snapshot differs from the last `reset`. */
export function unsavedGuard(snapshot: () => unknown) {
  const read = () => JSON.stringify(snapshot() ?? null);
  let clean = read();
  let active = true;
  const dirty = () => active && read() !== clean;
  const stop = route.guard(
    async () =>
      !dirty() ||
      (await confirm({
        title: "Discard changes?",
        message: "This page has changes that are not saved.",
        confirmLabel: "Discard changes",
        danger: true,
      })),
  );
  const beforeUnload = (event: BeforeUnloadEvent) => {
    if (dirty()) event.preventDefault();
  };
  addEventListener("beforeunload", beforeUnload);
  onDestroy(() => {
    stop();
    removeEventListener("beforeunload", beforeUnload);
  });
  return {
    get dirty() {
      return dirty();
    },
    /** Takes the current state as saved, once defaults filled in by child components have settled. */
    reset() {
      clean = read();
      void tick().then(() => (clean = read()));
    },
    /** Call after saving, before navigating away. */
    release() {
      active = false;
    },
  };
}
