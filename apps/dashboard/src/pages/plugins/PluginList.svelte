<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { all, api } from "../../lib/api";
  import { capabilities, capabilityName } from "../../lib/plugins";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Plugin, PluginInspection } from "../../lib/types";
  import { Button, Dialog, EmptyState, Icon, StatusDot, Switch, Table, Tabs, toast } from "../../ui";
  import InstallDialog from "./InstallDialog.svelte";
  import TrustBadge from "./TrustBadge.svelte";
  import { pluginTabs } from "./tabs";

  const list = new Resource(() => all<Plugin>("/plugins"), { collections: ["plugins"] });
  const admin = $derived(session.user?.instance_admin ?? false);
  let uploading = $state(false);
  let busy = $state(false);
  let over = $state(false);
  let input = $state<HTMLInputElement>();
  let inspection = $state.raw<PluginInspection>();
  const MAX = 16 * 1024 * 1024;

  async function upload(file: File | undefined) {
    if (!file) return;
    if (!file.name.endsWith(".mplug")) return void toast.error("Choose a file that ends with .mplug.");
    if (file.size > MAX) return void toast.error("The file is larger than 16 MiB.");
    busy = true;
    try {
      const form = new FormData();
      form.append("file", file);
      inspection = await api.post<PluginInspection>("/plugins/inspect", form);
      uploading = false;
    } catch (error) {
      toast.error(error);
    }
    busy = false;
    if (input) input.value = "";
  }
  async function toggle(p: Plugin, enabled: boolean) {
    await api.patch(`/plugins/${p.id}`, { enabled }).catch(toast.error);
    void list.refetch();
  }
</script>

<PageHeader
  title="Plugins"
  description={admin ? undefined : "Plugins are managed by the administrators of this instance."}
>
  {#snippet actions()}
    {#if admin}<Button icon="upload" onclick={() => (uploading = true)}>Upload plugin</Button>{/if}
  {/snippet}
</PageHeader>
<div class="stack">
  <Tabs label="Plugins" items={pluginTabs} value="installed" />
  <Loadable source={list} what="plugins">
    {#snippet children(plugins)}
      {#if plugins.length}
        <Table caption="Installed plugins">
          {#snippet head()}<tr>
              <th>Plugin</th><th class="md">Adds</th><th class="lg">Version</th><th>State</th><th class="min">
                Active
              </th>
            </tr>{/snippet}
          {#each plugins as p (p.id)}
            <tr>
              <td>
                <span class="row wrap">
                  <a class="name" href="/plugins/{p.id}">{p.name}</a><TrustBadge trust={p.trust} />
                </span>
                <div class="small muted">{p.description}</div>
              </td>
              <td class="md">
                {[...new Set(capabilities(p.manifest).map((c) => capabilityName(c.type)))].join(", ") || "–"}
              </td>
              <td class="lg num">{p.version}</td>
              <td>
                {#if p.last_error}<StatusDot status="down" label="Fault" />
                  <div class="small muted err">{p.last_error}</div>{:else if p.enabled}<StatusDot
                    status="up"
                    label="Running"
                  />{:else}<StatusDot status="paused" label="Off" />{/if}
              </td>
              <td class="min">
                <Switch
                  hideLabel
                  label="{p.name} is active"
                  checked={p.enabled}
                  disabled={!admin}
                  onchange={(on) => toggle(p, on)}
                />
              </td>
            </tr>
          {/each}
        </Table>
      {:else}
        <EmptyState
          art="no-plugins"
          title="No plugins installed"
          text="Plugins add monitor types, notification channels, provider feeds and panels. They run in isolation and only get the permissions you grant."
        >
          <Button variant="primary" href="/plugins/marketplace">Browse the marketplace</Button>
        </EmptyState>
      {/if}
    {/snippet}
  </Loadable>
</div>

<Dialog bind:open={uploading} title="Upload plugin" size="sm">
  <label
    class={["drop", over && "over"]}
    ondragover={(event) => (event.preventDefault(), (over = true))}
    ondragleave={() => (over = false)}
    ondrop={(event) => (event.preventDefault(), (over = false), void upload(event.dataTransfer?.files[0]))}
  >
    <Icon name="upload" size={20} />
    <span>{busy ? "Reading the file…" : "Choose a .mplug file or drop it here"}</span>
    <span class="small muted">Up to 16 MiB. Nothing is installed before you have seen its permissions.</span>
    <input
      bind:this={input}
      type="file"
      accept=".mplug"
      disabled={busy}
      onchange={(event) => upload(event.currentTarget.files?.[0])}
    />
  </label>
</Dialog>
<InstallDialog bind:inspection installed={list.data?.find((p) => p.id === inspection?.manifest.id)} />

<style>
  .name {
    color: var(--text);
    font-weight: 550;
  }
  .err {
    max-width: 40ch;
    overflow-wrap: anywhere;
  }
  .drop {
    display: grid;
    justify-items: center;
    gap: 6px;
    padding: var(--sp-6) var(--sp-4);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    text-align: center;
    cursor: pointer;
  }
  .drop:hover,
  .over {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .drop:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
</style>
