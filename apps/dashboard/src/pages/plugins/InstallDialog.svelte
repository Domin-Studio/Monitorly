<script lang="ts">
  import { api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { go } from "../../lib/location.svelte";
  import { capabilities, capabilityName, trustText } from "../../lib/plugins";
  import type { Plugin, PluginInspection } from "../../lib/types";
  import { Button, Callout, Checkbox, Dialog, toast } from "../../ui";
  import TrustBadge from "./TrustBadge.svelte";

  interface Props {
    inspection: PluginInspection | undefined;
    installed?: Plugin;
  }
  let { inspection = $bindable(), installed }: Props = $props();
  let granted = $state<string[]>([]);
  let understood = $state(false);
  const form = new Form();
  const refused = $derived((inspection?.permissions ?? []).filter((p) => !granted.includes(p.id)));
  const added = (id: string) => installed !== undefined && !installed.granted.includes(id);

  $effect.pre(() => {
    if (!inspection) return;
    // Sensitive permissions are never ticked in advance; an update keeps what was decided before.
    granted = inspection.permissions
      .filter((p) => (installed ? installed.granted.includes(p.id) : !p.sensitive))
      .map((p) => p.id);
    understood = false;
  });
  async function install() {
    const i = inspection;
    if (!i) return;
    await form.submit(async () => {
      const plugin = await api.post<Plugin>("/plugins/install", {
        upload_id: i.upload_id,
        granted: $state.snapshot(granted),
      });
      toast.success(
        installed
          ? `${plugin.name} updated to ${plugin.version}.`
          : `${plugin.name} is installed and running.`,
      );
      inspection = undefined;
      await go(`/plugins/${plugin.id}`);
    });
  }
</script>

<Dialog
  open={inspection !== undefined}
  title={inspection
    ? `${installed ? "Update" : "Install"} ${inspection.manifest.name} ${inspection.manifest.version}`
    : ""}
  onsubmit={install}
  onclose={() => (inspection = undefined)}
>
  {#if inspection}
    <div class="stack">
      <p>{inspection.manifest.description}</p>
      <p class="row wrap">
        <TrustBadge trust={inspection.trust} /><span class="muted">
          By {inspection.manifest.author}. {trustText[inspection.trust]}
        </span>
      </p>
      {#if !inspection.compatible}
        <Callout tone="danger" title="This plugin cannot be installed">
          {inspection.problems.join(". ")}
        </Callout>
      {:else}
        {#each inspection.problems as problem (problem)}<Callout tone="warning">{problem}</Callout>{/each}
        <div>
          <h3>Adds</h3>
          <p>
            {capabilities(inspection.manifest)
              .map((c) => `${capabilityName(c.type)}${c.name ? `: ${c.name}` : ""}`)
              .join(", ") || "Nothing visible. It reacts to events."}
          </p>
        </div>
        <fieldset>
          <legend><h3>Permissions</h3></legend>
          {#each inspection.permissions as p (p.id)}
            <div class="permission">
              <Checkbox
                checked={granted.includes(p.id)}
                onchange={(on) => (granted = on ? [...granted, p.id] : granted.filter((g) => g !== p.id))}
              >
                <span class="title">{p.title}</span>{#if p.sensitive}<span class="sensitive">
                    Sensitive
                  </span>{/if}{#if added(p.id)}<span class="sensitive">New</span>{/if}
                <span class="detail">{p.detail}</span>
              </Checkbox>
            </div>
          {:else}
            <p class="muted">None. The plugin only computes with what Monitorly passes to it.</p>
          {/each}
        </fieldset>
        {#if refused.length}<p class="muted small">
            Without a permission the plugin still runs, but whatever needs it fails with a message that names
            it. You can change this later.
          </p>{/if}
        {#if inspection.trust === "unsigned"}<Checkbox bind:checked={understood}>
            I trust the source of this file
          </Checkbox>{/if}
      {/if}
    </div>
  {/if}
  {#snippet footer()}
    <Button onclick={() => (inspection = undefined)}>Cancel</Button>
    {#if inspection?.compatible}
      <Button
        type="submit"
        variant="primary"
        loading={form.busy}
        disabled={inspection.trust === "unsigned" && !understood}
      >
        {installed ? "Update" : "Install"} plugin
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  h3 {
    margin-bottom: 4px;
  }
  .permission {
    padding: 8px 0;
    border-bottom: 1px solid var(--border);
  }
  .title {
    font-weight: 550;
  }
  .sensitive {
    margin-left: 8px;
    color: var(--degraded-text);
    font-size: var(--fs-sm);
  }
  .detail {
    display: block;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
</style>
