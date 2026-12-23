<script lang="ts">
  import { all } from "../../lib/api";
  import { clock } from "../../lib/clock.svelte";
  import { dateTime, relative } from "../../lib/format";
  import type { StatusPageVersion } from "../../lib/types";
  import { Badge, Button, Callout, EmptyState, Skeleton, toast } from "../../ui";
  import { normaliseLayout } from "../model/schema";
  import { useEditor } from "../store.svelte";

  const store = useEditor();
  let versions = $state.raw<StatusPageVersion[] | null>(null);
  let error = $state("");
  let opening = $state<number>();

  async function load() {
    error = "";
    try {
      versions = await all<StatusPageVersion>(`${store.path}/versions`);
    } catch (e) {
      error = (e as Error).message;
    }
  }
  $effect(() => {
    // Publishing adds a version.
    void store.page.published_version;
    void load();
  });

  async function view(version: StatusPageVersion) {
    opening = version.version;
    try {
      const full = await store.version(version.version);
      store.select(null);
      store.viewing = { version: full, layout: normaliseLayout(full.layout) };
      store.say(`Showing version ${version.version}`);
    } catch (e) {
      toast.error(e);
    } finally {
      opening = undefined;
    }
  }
</script>

<div class="panel-body">
  {#if error}
    <Callout tone="danger">
      {error}
      {#snippet action()}<Button size="sm" onclick={load}>Try again</Button>{/snippet}
    </Callout>
  {:else if versions === null}
    <Skeleton rows={4} height={44} />
  {:else if versions.length === 0}
    <EmptyState
      compact
      title="Nothing published yet"
      text="Every time you publish, the version is kept here and can be restored."
    />
  {:else}
    <ul>
      <li>
        <button
          type="button"
          class="version"
          aria-pressed={store.viewing === null}
          onclick={() => (store.viewing = null)}
        >
          <span class="line"><strong>Current draft</strong></span>
          <span class="meta">
            {store.hasChanges ? "Has unpublished changes" : "Same as the published page"}
          </span>
        </button>
      </li>
      {#each versions as v (v.version)}
        <li>
          <button
            type="button"
            class="version"
            aria-pressed={store.viewing?.version.version === v.version}
            aria-busy={opening === v.version}
            onclick={() => view(v)}
          >
            <span class="line">
              <strong>Version {v.version}</strong>
              {#if v.version === store.page.published_version}<Badge tone="up">Live</Badge>{/if}
            </span>
            {#if v.note}<span class="note">{v.note}</span>{/if}
            <span class="meta" title={dateTime(v.created_at)}>
              {v.author}, {relative(v.created_at, clock.now)}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .panel-body {
    padding: var(--sp-3);
  }
  ul {
    display: grid;
    gap: 2px;
  }
  .version {
    display: grid;
    gap: 2px;
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-radius: var(--radius);
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .version:hover {
    background: var(--surface-hover);
  }
  .version[aria-pressed="true"] {
    background: var(--accent-soft);
  }
  .version[aria-busy="true"] {
    opacity: 0.6;
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  strong {
    font-weight: 600;
  }
  .note {
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }
  .meta {
    font-size: var(--fs-xs);
    color: var(--text-2);
  }
</style>
