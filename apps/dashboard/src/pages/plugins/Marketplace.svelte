<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { all, api } from "../../lib/api";
  import { date, number, relative } from "../../lib/format";
  import { capabilityName, newer } from "../../lib/plugins";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { MarketplaceEntry, Plugin, PluginInspection } from "../../lib/types";
  import { Badge, Button, Drawer, EmptyState, Input, Select, Tabs, toast } from "../../ui";
  import InstallDialog from "./InstallDialog.svelte";
  import { pluginTabs } from "./tabs";

  const source = new Resource(
    async (signal) => {
      const [market, installed] = await Promise.all([
        api.get<{ plugins: MarketplaceEntry[]; fetched_at: number }>("/plugins/marketplace", undefined, {
          signal,
        }),
        all<Plugin>("/plugins"),
      ]);
      return { ...market, installed };
    },
    { collections: ["plugins"] },
  );
  const admin = $derived(session.user?.instance_admin ?? false);
  let query = $state("");
  let category = $state("");
  let detail = $state.raw<MarketplaceEntry>();
  let inspection = $state.raw<PluginInspection>();
  let busy = $state<string>();
  const shown = $derived(
    (source.data?.plugins ?? []).filter(
      (p) =>
        (!category || p.categories.includes(category)) &&
        `${p.name} ${p.description} ${p.author}`.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  );
  const have = (id: string) => source.data?.installed.find((p) => p.id === id);
  const updatable = (p: MarketplaceEntry) => {
    const current = have(p.id);
    return current !== undefined && p.versions.length > 0 && newer(p.versions[0].version, current.version);
  };
  async function inspect(p: MarketplaceEntry) {
    busy = p.id;
    try {
      inspection = await api.post<PluginInspection>("/plugins/inspect", { marketplace_id: p.id });
      detail = undefined;
    } catch (error) {
      toast.error(error);
    }
    busy = undefined;
  }
</script>

{#snippet action(p: MarketplaceEntry)}
  {#if have(p.id) && !updatable(p)}<Badge tone="up">Installed</Badge>
  {:else if admin && p.versions.length}<Button size="sm" loading={busy === p.id} onclick={() => inspect(p)}>
      {have(p.id) ? "Update" : "Install"}
    </Button>
  {:else if updatable(p)}<Badge>Update available</Badge>{/if}
{/snippet}

<PageHeader
  title="Plugins"
  description={admin ? undefined : "Plugins are managed by the administrators of this instance."}
/>
<div class="stack">
  <Tabs label="Plugins" items={pluginTabs} value="marketplace" />
  <Loadable {source} what="the marketplace">
    {#snippet children({ plugins, fetched_at })}
      {#if plugins.length}
        <div class="row wrap">
          <div class="search">
            <Input
              type="search"
              icon="search"
              placeholder="Search plugins"
              aria-label="Search plugins"
              bind:value={query}
            />
          </div>
          <div class="category">
            <Select
              aria-label="Category"
              bind:value={category}
              options={[
                { value: "", label: "All categories" },
                ...[...new Set(plugins.flatMap((p) => p.categories))]
                  .sort()
                  .map((c) => ({ value: c, label: c.charAt(0).toUpperCase() + c.slice(1) })),
              ]}
            />
          </div>
        </div>
        <ul>
          {#each shown as p (p.id)}
            <li>
              <span class="icon">
                {#if p.icon?.startsWith("data:image/")}<img
                    src={p.icon}
                    alt=""
                    width="36"
                    height="36"
                  />{:else}{p.name.charAt(0)}{/if}
              </span>
              <div class="text">
                <button type="button" onclick={() => (detail = p)}>{p.name}</button>
                <p>{p.description}</p>
                <p class="small muted">
                  {[
                    p.author,
                    p.versions[0]?.version,
                    p.downloads !== undefined && `${number(p.downloads)} downloads`,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </div>
              {@render action(p)}
            </li>
          {:else}<li class="muted">No plugin matches.</li>{/each}
        </ul>
        <p class="faint small">Catalogue read {relative(fetched_at, Date.now())}.</p>
      {:else}
        <EmptyState
          art="no-plugins"
          title="The marketplace is empty"
          text="The catalogue of this instance lists no plugins. An administrator can set its address under Settings, Instance."
        />
      {/if}
    {/snippet}
  </Loadable>
</div>

<Drawer open={detail !== undefined} title={detail?.name ?? ""} onclose={() => (detail = undefined)}>
  {#if detail}
    {const p = $derived(detail)}
    {const latest = $derived(p.versions[0])}
    <div class="stack loose">
      <div class="stack">
        <p>{p.description}</p>
        <div class="row wrap">
          {@render action(p)}{#if p.homepage}<Button
              size="sm"
              variant="ghost"
              icon="external"
              href={p.homepage}
              target="_blank"
              rel="noopener noreferrer"
            >
              Website
            </Button>{/if}
        </div>
        <p class="muted small">
          {[`By ${p.author}`, p.license && `Licence ${p.license}`, latest && `Version ${latest.version}`]
            .filter(Boolean)
            .join(". ")}
        </p>
      </div>
      {#if latest}
        {#if latest.capabilities.length}<div>
            <h3>Adds</h3>
            <p>{latest.capabilities.map(capabilityName).join(", ")}</p>
          </div>{/if}
        <div>
          <h3>Permissions it asks for</h3>
          {#each latest.permissions as perm (perm.id)}<div class="perm">
              <p>
                {perm.title}{#if perm.sensitive}<span class="sensitive">Sensitive</span>{/if}
              </p>
              <p class="small muted">{perm.detail}</p>
            </div>{:else}<p class="muted">None</p>{/each}
        </div>
      {/if}
      <div>
        <h3>Versions</h3>
        {#each p.versions as v (v.version)}
          <div class="perm">
            <p>{v.version} <span class="muted">{date(Date.parse(v.published_at))}</span></p>
            {#if v.changelog}<p class="small muted log">{v.changelog}</p>{/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}
</Drawer>
<InstallDialog bind:inspection installed={have(String(inspection?.manifest.id))} />

<style>
  .search {
    flex: 0 1 280px;
  }
  .category {
    width: 180px;
  }
  ul {
    border-top: 1px solid var(--border);
  }
  li {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    padding: 14px 0;
    border-bottom: 1px solid var(--border);
  }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 36px;
    height: 36px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-weight: 600;
    color: var(--text-2);
    overflow: hidden;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .text p {
    max-width: 76ch;
  }
  .text button {
    padding: 0;
    border: 0;
    background: none;
    font-weight: 600;
    cursor: pointer;
  }
  .text button:hover {
    color: var(--accent-text);
    text-decoration: underline;
  }
  h3 {
    margin-bottom: 4px;
  }
  .perm {
    padding: 7px 0;
    border-bottom: 1px solid var(--border);
  }
  .sensitive {
    margin-left: 8px;
    color: var(--degraded-text);
    font-size: var(--fs-sm);
  }
  .log {
    white-space: pre-line;
  }
</style>
