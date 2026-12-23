<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PagedTable from "../../components/PagedTable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import SchemaForm from "../../components/SchemaForm.svelte";
  import Section from "../../components/Section.svelte";
  import { api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { date, dateTime } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { go } from "../../lib/location.svelte";
  import { capabilities, capabilityName, trustText } from "../../lib/plugins";
  import { Resource } from "../../lib/resource.svelte";
  import { hasFields } from "../../lib/schema";
  import { session } from "../../lib/session.svelte";
  import type { JsonObject, Plugin, PluginLog } from "../../lib/types";
  import { Button, Callout, confirm, StatusDot, toast } from "../../ui";
  import DataSources from "./DataSources.svelte";
  import TrustBadge from "./TrustBadge.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const base = $derived(`/plugins/${id}`);
  const plugin = new Resource((signal) => api.get<Plugin>(base, undefined, { signal }), {
    collections: ["plugins"],
  });
  const logs = new PagedList<PluginLog>(() => ({ path: `${base}/logs` }), {
    limit: 50,
    collections: ["plugins"],
  });
  const admin = $derived(session.user?.instance_admin ?? false);
  let settings = $state<JsonObject>();
  const form = new Form();
  $effect(() => {
    if (plugin.data && !settings) settings = structuredClone(plugin.data.settings ?? {});
  });

  async function patch(change: Record<string, unknown>, message: string) {
    try {
      await api.patch(base, change);
      toast.success(message);
    } catch (error) {
      toast.error(error);
    }
    void plugin.refetch();
  }
  async function save() {
    const done = await form.submit(async () => {
      const saved = await api.patch<Plugin | undefined>(base, { settings: $state.snapshot(settings) });
      if (saved?.settings) settings = structuredClone(saved.settings);
    });
    if (done) {
      toast.success("Settings saved.");
      void plugin.refetch();
    }
  }
  async function revoke(p: Plugin, permission: string) {
    const ok = await confirm({
      title: "Withdraw this permission?",
      message:
        "Whatever the plugin needs it for fails from now on. To grant it again, install the plugin once more.",
      confirmLabel: "Withdraw permission",
      danger: true,
    });
    if (ok) await patch({ granted: p.granted.filter((g) => g !== permission) }, "Permission withdrawn.");
  }
  async function uninstall(p: Plugin) {
    const ok = await confirm({
      title: `Uninstall ${p.name}?`,
      message:
        "Its settings and stored data are deleted. Monitors, channels and panels that use it stop working.",
      confirmLabel: "Uninstall plugin",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.delete(base);
      toast.success(`${p.name} is uninstalled.`);
      await go("/plugins");
    } catch (error) {
      toast.error(error);
    }
  }
  /** Permission IDs are readable enough where the server gives no text: `http:api.example.com`. */
  function describe(permission: string): string {
    const [kind, value] = permission.split(/:(.*)/s);
    if (kind === "http") return value === "*" ? "Connect to any website" : `Connect to ${value}`;
    if (kind === "secret" || kind === "secrets") return `Read the secret ${value}`;
    return (
      {
        private_network: "Reach your private network",
        authenticate: "Check sign-in credentials",
        events: "Receive events",
        storage: "Store data",
      }[kind] ?? permission
    );
  }
</script>

<Loadable source={plugin} what="the plugin">
  {#snippet children(p)}
    <PageHeader title={p.name} description={p.description} parent={{ label: "Plugins", href: "/plugins" }}>
      {#snippet meta()}<TrustBadge trust={p.trust} />{/snippet}
      {#snippet actions()}
        {#if admin}
          <Button
            icon={p.enabled ? "pause" : "play"}
            variant={p.enabled ? "secondary" : "primary"}
            onclick={() =>
              patch({ enabled: !p.enabled }, p.enabled ? "The plugin is off." : "The plugin is running.")}
          >
            {p.enabled ? "Turn off" : "Turn on"}
          </Button>
          <Button variant="danger" icon="trash" onclick={() => uninstall(p)}>Uninstall</Button>
        {/if}
      {/snippet}
    </PageHeader>
    {#if p.last_error}<Callout
        tone="danger"
        title={p.enabled ? "The last call failed" : "This plugin was turned off after a fault"}
      >
        {p.last_error}
      </Callout>{/if}

    <div>
      <Section split title="About">
        <dl>
          <div>
            <dt>State</dt>
            <dd><StatusDot status={p.enabled ? "up" : "paused"} label={p.enabled ? "Running" : "Off"} /></dd>
          </div>
          <div>
            <dt>Version</dt>
            <dd>{p.version}</dd>
          </div>
          <div>
            <dt>Author</dt>
            <dd>{p.author}</dd>
          </div>
          <div>
            <dt>Installed</dt>
            <dd>
              {date(p.installed_at)}{p.updated_at > p.installed_at ? `, updated ${date(p.updated_at)}` : ""}
            </dd>
          </div>
          <div>
            <dt>Origin</dt>
            <dd>{trustText[p.trust]}</dd>
          </div>
          {#if p.manifest.homepage}<div>
              <dt>Website</dt>
              <dd>
                <a href={p.manifest.homepage} target="_blank" rel="noopener noreferrer">
                  {p.manifest.homepage}
                </a>
              </dd>
            </div>{/if}
          <div>
            <dt>Adds</dt>
            <dd>
              {#each capabilities(p.manifest) as c, i (i)}<div>
                  {capabilityName(c.type)}{c.name ? `: ${c.name}` : ""}
                </div>{:else}–{/each}
            </dd>
          </div>
        </dl>
      </Section>

      {#if settings && hasFields(p.manifest.settings_schema)}
        <Section
          split
          title="Settings"
          description="Apply to every organisation on this instance. Passwords are stored encrypted."
        >
          <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
            <SchemaForm
              schema={p.manifest.settings_schema}
              bind:value={settings}
              errors={form.errors}
              disabled={!admin}
            />
            {#if admin}<div>
                <Button type="submit" variant="primary" loading={form.busy}>Save settings</Button>
              </div>{/if}
          </form>
        </Section>
      {/if}

      {#if capabilities(p.manifest).some((c) => c.type === "data_source") && session.can("plugins:read")}
        <Section
          split
          title="Data"
          description="Reads the current values from the plugin. Nothing is stored."
        >
          <DataSources plugin={p} />
        </Section>
      {/if}

      <Section
        split
        title="Permissions"
        description="Monitorly checks every request of the plugin against this list."
      >
        <ul>
          {#each p.granted as permission (permission)}
            <li class="row">
              <span class="grow">{describe(permission)}</span>{#if admin}<Button
                  size="sm"
                  variant="ghost"
                  onclick={() => revoke(p, permission)}
                >
                  Withdraw
                </Button>{/if}
            </li>
          {:else}<li class="muted">None granted</li>{/each}
        </ul>
      </Section>

      <Section split title="Log" description="Messages of the plugin and every fault.">
        <PagedTable list={logs} caption="Plugin log" what="log entries" emptyTitle="Nothing logged yet">
          {#snippet head()}<tr><th>Time</th><th>Level</th><th>Message</th></tr>{/snippet}
          {#snippet row(l)}
            <tr>
              <td class="min num">{dateTime(l.at)}</td><td class={["min", l.level]}>{l.level}</td><td
                class="message"
              >
                {l.message}
              </td>
            </tr>
          {/snippet}
        </PagedTable>
      </Section>
    </div>
  {/snippet}
</Loadable>

<style>
  dl div:not(dd div) {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: var(--sp-3);
    padding: 5px 0;
  }
  dt {
    color: var(--text-2);
  }
  dd,
  .message {
    overflow-wrap: anywhere;
  }
  li {
    min-height: 40px;
    padding: 5px 0;
    border-bottom: 1px solid var(--border);
  }
  .error {
    color: var(--down-text);
  }
  .warn {
    color: var(--degraded-text);
  }
</style>
