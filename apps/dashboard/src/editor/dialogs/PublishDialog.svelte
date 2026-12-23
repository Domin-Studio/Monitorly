<script lang="ts">
  import { Button, Callout, Dialog, Field, Icon, Textarea, toast } from "../../ui";
  import type { IconName } from "../../ui/icons";
  import { contrastIssues, visiblePalettes } from "../model/color";
  import { summarise, type Change } from "../model/diff";
  import { linkProblem } from "../model/links";
  import { forStorage } from "../model/storage";
  import { allBlocks } from "../model/ops";
  import { useEditor } from "../store.svelte";

  let { open = $bindable(false) }: { open?: boolean } = $props();
  const store = useEditor();
  let note = $state("");
  let busy = $state(false);
  let error = $state("");

  const first = $derived(store.published === null);
  const changes = $derived(
    open && store.published ? summarise(store.published, forStorage(store.layout)) : [],
  );
  const ICONS: Record<Change["kind"], IconName> = {
    added: "plus",
    removed: "minus",
    changed: "edit",
    moved: "drag",
  };
  const NAMES: Record<Change["kind"], string> = {
    added: "Added",
    removed: "Removed",
    changed: "Changed",
    moved: "Moved",
  };
  const SHOWN = 12;
  let expanded = $state(false);

  /** Things worth a look before visitors see them. None of them blocks publishing. */
  const checks = $derived.by(() => {
    if (!open) return [];
    const out: string[] = [];
    const blocks = allBlocks(store.layout);
    if (!blocks.length) out.push("The page has no blocks.");
    const known = new Set(store.monitors.map((m) => m.id));
    for (const b of blocks) {
      if (b.type === "monitor_list" && !b.props.monitors.length) out.push("A monitor list has no monitors.");
      if (b.type === "response_chart" && !b.props.monitors.length)
        out.push("A response time chart has no monitors.");
      if (b.type === "service_groups" && b.props.groups.some((g) => !g.monitors.length))
        out.push("A service group has no monitors.");
      if (b.type === "image" && !b.props.url) out.push("An image block has no picture.");
      if (b.type === "image" && b.props.url && !b.props.alt)
        out.push("An image has no description for screen readers.");
      if (b.type === "button" && (!b.props.url || linkProblem(b.props.url)))
        out.push(`The button “${b.props.label}” has no valid address.`);
      if (
        (b.type === "header" || b.type === "footer" || b.type === "social_links") &&
        b.props.links.some((l) => !l.url || linkProblem(l.url))
      )
        out.push("Some links have no valid address and are left out.");
      if (b.type === "monitor_list" && known.size && b.props.monitors.some((m) => !known.has(m.id)))
        out.push("A monitor list contains a deleted monitor.");
    }
    const { theme } = store.layout;
    if (visiblePalettes(theme).some((p) => contrastIssues(theme[p]).length))
      out.push("Some theme colours have too little contrast.");
    return [...new Set(out)];
  });

  async function publish() {
    busy = true;
    error = "";
    try {
      const version = await store.publish(note.trim());
      open = false;
      note = "";
      toast.success(`Version ${version.version} is live`, {
        label: "View page",
        run: () => window.open(`/status/${store.page.slug}`, "_blank", "noopener"),
      });
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  bind:open
  title={first ? "Publish page" : "Publish changes"}
  description="Visitors see the new version immediately."
  onsubmit={publish}
>
  <div class="stack">
    {#if first}
      <p>
        This page has not been published before. It becomes available at <strong>
          /status/{store.page.slug}
        </strong>.
      </p>
    {:else if changes.length}
      <div>
        <h3>
          {changes.length === 1 ? "1 change" : `${changes.length} changes`} since version {store.page
            .published_version}
        </h3>
        <ul class="changes">
          {#each expanded ? changes : changes.slice(0, SHOWN) as change, i (i)}
            <li class={change.kind}>
              <Icon name={ICONS[change.kind]} label={NAMES[change.kind]} />{change.text}
            </li>
          {/each}
        </ul>
        {#if changes.length > SHOWN && !expanded}
          <Button size="sm" variant="ghost" onclick={() => (expanded = true)}>
            Show {changes.length - SHOWN} more
          </Button>
        {/if}
      </div>
    {:else}
      <p>Nothing has changed since version {store.page.published_version}.</p>
    {/if}
    {#if checks.length}
      <Callout tone="warning" title="Worth checking first">
        <ul class="checks">
          {#each checks as check (check)}<li>{check}</li>{/each}
        </ul>
      </Callout>
    {/if}
    <Field label="Note" optional help="Shown in the version history, for example why the page changed.">
      <Textarea rows={2} maxlength={300} bind:value={note} />
    </Field>
    {#if error}<Callout tone="danger" title="The page was not published">{error}</Callout>{/if}
  </div>
  {#snippet footer()}
    <Button onclick={() => (open = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={busy} disabled={!first && changes.length === 0}>
      Publish
    </Button>
  {/snippet}
</Dialog>

<style>
  h3 {
    margin-bottom: var(--sp-2);
  }
  .changes {
    display: grid;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    max-height: 280px;
    overflow: auto;
  }
  .changes li {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
    padding: 6px var(--sp-3);
    font-size: var(--fs-sm);
  }
  .changes li + li {
    border-top: 1px solid var(--border);
  }
  .changes :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--text-3);
  }
  .checks {
    display: grid;
    gap: 2px;
    font-size: var(--fs-sm);
  }
</style>
