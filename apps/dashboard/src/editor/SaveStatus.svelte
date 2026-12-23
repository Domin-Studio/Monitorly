<script lang="ts">
  import { Icon } from "../ui";
  import type { IconName } from "../ui/icons";
  import type { SaveState } from "./model/autosave";
  import { useEditor } from "./store.svelte";

  const store = useEditor();
  const LOOK: Record<SaveState, { text: string; icon: IconName; tone: string }> = {
    saved: { text: "Draft saved", icon: "check", tone: "" },
    pending: { text: "Saving", icon: "refresh", tone: "" },
    saving: { text: "Saving", icon: "refresh", tone: "" },
    offline: { text: "Not saved, retrying", icon: "cloud", tone: "warn" },
    conflict: { text: "Saving paused", icon: "incident", tone: "warn" },
    error: { text: "Not saved", icon: "error", tone: "bad" },
  };
  const look = $derived(LOOK[store.saveState]);
</script>

<span class={["save", look.tone]} role="status" title={store.saveMessage || undefined}>
  <Icon name={look.icon} /><span class="text">{look.text}</span>
</span>

<style>
  .save {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    color: var(--text-3);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .warn {
    color: var(--degraded);
  }
  .bad {
    color: var(--down);
  }
  @media (max-width: 759px) {
    .save:not(.warn, .bad) .text {
      display: none;
    }
  }
</style>
