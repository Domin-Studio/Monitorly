<script lang="ts">
  import { all } from "../lib/api";
  import { go } from "../lib/location.svelte";
  import { target } from "../lib/monitors";
  import { score } from "../lib/search";
  import { session } from "../lib/session.svelte";
  import { theme } from "../lib/theme.svelte";
  import type { Monitor, StatusPage } from "../lib/types";
  import { Icon, StatusDot, type IconName, type StatusKind } from "../ui";
  import { palette } from "./palette.svelte";

  interface Entry {
    id: string;
    label: string;
    hint: string;
    group: string;
    icon?: IconName;
    status?: StatusKind;
    run: () => void;
  }
  const id = $props.id();
  let dialog = $state<HTMLDialogElement>();
  let query = $state("");
  let index = $state(0);
  let monitors = $state.raw<Monitor[]>([]);
  let pages = $state.raw<StatusPage[]>([]);

  const link = (label: string, href: string, icon: IconName, group = "Pages", hint = ""): Entry => ({
    id: href + label,
    label,
    hint,
    group,
    icon,
    run: () => void go(href),
  });
  const fixed = $derived<Entry[]>([
    link("Overview", "/", "overview"),
    link("Monitors", "/monitors", "monitor"),
    link("Status pages", "/status-pages", "page"),
    link("Heartbeats", "/heartbeats", "heartbeat"),
    link("Agents", "/agents", "server"),
    link("Providers", "/providers", "cloud"),
    link("Provider announcements", "/providers/announcements", "cloud"),
    link("Incidents", "/incidents", "incident"),
    link("Maintenance", "/incidents/maintenance", "wrench"),
    link("Notification channels", "/notifications", "bell"),
    link("Notification rules", "/notifications/rules", "bell"),
    link("Delivery history", "/notifications/deliveries", "history"),
    link("Plugins", "/plugins", "plugin"),
    link("Plugin marketplace", "/plugins/marketplace", "plugin"),
    link("Analytics", "/analytics", "chart"),
    link("Profile", "/settings/profile", "user"),
    link("Security and sessions", "/settings/security", "shield"),
    link("Automations", "/settings/automations", "bolt"),
    ...(session.can("org:write")
      ? [
          link("Organisation settings", "/settings/organisation", "settings"),
          link("Members", "/settings/members", "users"),
          link("Secrets", "/settings/secrets", "key"),
          link("API tokens", "/settings/tokens", "code"),
          link("Audit log", "/settings/audit", "history"),
        ]
      : []),
    ...(session.can("monitors:write")
      ? [
          link("Create monitor", "/monitors/new", "plus", "Actions"),
          link("Create heartbeat", "/monitors/new?type=heartbeat", "plus", "Actions"),
          link("Report an incident", "/incidents/new", "plus", "Actions"),
        ]
      : []),
    {
      id: "theme",
      label: theme.dark ? "Use light theme" : "Use dark theme",
      hint: "",
      group: "Actions",
      icon: theme.dark ? "sun" : "moon",
      run: () => theme.set(theme.dark ? "light" : "dark"),
    },
  ]);
  const entries = $derived<Entry[]>([
    ...monitors.map((m) => ({
      id: m.id,
      label: m.name,
      hint: target(m.spec),
      group: "Monitors",
      status: m.status,
      run: () => void go(`/monitors/${m.id}`),
    })),
    ...pages.map((p) => link(p.name, `/status-pages/${p.id}`, "page", "Status pages", `/status/${p.slug}`)),
    ...fixed,
  ]);
  const groups = ["Monitors", "Status pages", "Pages", "Actions"];
  const shown = $derived.by(() => {
    if (!query.trim())
      return fixed.filter((e) => e.group === "Pages").concat(fixed.filter((e) => e.group === "Actions"));
    const ranked = entries
      .map((entry) => ({
        entry,
        score: score(entry.label, query) * 2 || score(`${entry.label} ${entry.hint}`, query),
      }))
      .filter((r) => r.score > 0)
      .sort((a, b) => b.score - a.score);
    const best = (group: string) =>
      Math.max(0, ...ranked.filter((r) => r.entry.group === group).map((r) => r.score));
    return groups
      .toSorted((a, b) => best(b) - best(a))
      .flatMap((group) =>
        ranked
          .filter((r) => r.entry.group === group)
          .slice(0, 8)
          .map((r) => r.entry),
      );
  });

  $effect(() => {
    if (!dialog) return;
    if (palette.open && !dialog.open) {
      query = "";
      index = 0;
      dialog.showModal();
      const base = session.base;
      Promise.all([all<Monitor>(`${base}/monitors`), all<StatusPage>(`${base}/status-pages`)]).then(
        ([m, p]) => ((monitors = m), (pages = p)),
        () => {}, // Pages and actions still work without the lists.
      );
    } else if (!palette.open && dialog.open) dialog.close();
  });
  $effect(() => {
    void query;
    index = 0;
  });

  function run(entry: Entry | undefined) {
    if (!entry) return;
    palette.open = false;
    entry.run();
  }
  function key(event: KeyboardEvent) {
    if (event.key === "ArrowDown") index = (index + 1) % Math.max(1, shown.length);
    else if (event.key === "ArrowUp") index = (index - 1 + shown.length) % Math.max(1, shown.length);
    else if (event.key === "Enter") run(shown[index]);
    else return;
    event.preventDefault();
    document.getElementById(`${id}-${index}`)?.scrollIntoView({ block: "nearest" });
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === "k"
    ) {
      event.preventDefault();
      palette.open = !palette.open;
    }
  }}
/>

<dialog
  bind:this={dialog}
  aria-label="Search and commands"
  onclose={() => (palette.open = false)}
  onclick={(event) => {
    if (event.target === dialog) palette.open = false;
  }}
>
  {#if palette.open}
    <div class="field">
      <Icon name="search" />
      <!-- svelte-ignore a11y_autofocus -->
      <input
        type="text"
        role="combobox"
        aria-expanded="true"
        aria-controls="{id}-list"
        aria-activedescendant={shown.length ? `${id}-${index}` : undefined}
        aria-label="Search monitors, pages and actions"
        placeholder="Search monitors, pages and actions"
        autocomplete="off"
        spellcheck="false"
        autofocus
        bind:value={query}
        onkeydown={key}
      />
      <kbd>Esc</kbd>
    </div>
    <div class="list" id="{id}-list" role="listbox" aria-label="Results">
      {#each shown as entry, i (entry.id)}
        {#if entry.group !== shown[i - 1]?.group}<div class="group" role="presentation">
            {entry.group}
          </div>{/if}
        <!-- Focus stays in the input; the keyboard is handled there. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          id="{id}-{i}"
          class="entry"
          role="option"
          tabindex="-1"
          aria-selected={i === index}
          onpointermove={() => (index = i)}
          onclick={() => run(entry)}
        >
          {#if entry.status}<span class="mark"><StatusDot status={entry.status} /></span>
          {:else if entry.icon}<Icon name={entry.icon} />{/if}
          <span class="truncate">{entry.label}</span>
          <span class="hint truncate">{entry.hint}</span>
        </div>
      {:else}
        <p class="none" role="presentation">No match for “{query}”.</p>
      {/each}
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(600px, calc(100vw - 24px));
    margin-top: 12vh;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-pop);
    overflow: hidden;
  }
  dialog::backdrop {
    background: rgb(10 13 20 / 0.4);
  }
  .field {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border);
    color: var(--text-3);
  }
  input {
    flex: 1;
    min-width: 0;
    height: 48px;
    border: 0;
    background: none;
    color: var(--text);
    font-size: var(--fs-lg);
    outline: none;
  }
  input::placeholder {
    color: var(--text-3);
  }
  kbd {
    font-family: var(--font);
    font-size: var(--fs-xs);
  }
  .list {
    max-height: min(420px, 60vh);
    overflow-y: auto;
    padding: 6px;
  }
  .group {
    padding: 8px 8px 4px;
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 0 8px;
    border-radius: var(--radius);
    cursor: pointer;
  }
  .entry :global(svg) {
    color: var(--text-3);
  }
  .mark {
    display: grid;
    place-items: center;
    width: 16px;
  }
  .entry[aria-selected="true"] {
    background: var(--surface-hover);
  }
  .hint {
    margin-left: auto;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .none {
    padding: var(--sp-5) var(--sp-3);
    color: var(--text-2);
  }
</style>
