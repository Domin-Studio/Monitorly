<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { plural } from "../../lib/format";
  import { formatNames } from "../../lib/providers";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Provider } from "../../lib/types";
  import {
    Badge,
    Button,
    confirm,
    Dialog,
    EmptyState,
    Field,
    Input,
    Segmented,
    StatusDot,
    Switch,
    Table,
    Tabs,
    TagInput,
    toast,
  } from "../../ui";
  import CustomProvider from "./CustomProvider.svelte";
  import { providerTabs } from "./tabs";

  const base = session.base;
  const list = new Resource(() => all<Provider>(`${base}/providers`), { collections: ["providers"] });
  const canWrite = $derived(session.can("providers:write"));
  let query = $state("");
  let show = $state<"all" | "subscribed" | "custom">("all");
  const shown = $derived(
    (list.data ?? [])
      .filter(
        (p) =>
          (show === "all" || (show === "custom" ? p.custom : p.subscribed)) &&
          `${p.name} ${p.website}`.toLowerCase().includes(query.trim().toLowerCase()),
      )
      .sort(
        (a, b) =>
          Number(b.subscribed) - Number(a.subscribed) ||
          b.active_incidents - a.active_incidents ||
          a.name.localeCompare(b.name),
      ),
  );

  async function patch(p: Provider, change: Partial<Provider>) {
    list.data = list.data?.map((x) => (x.id === p.id ? { ...x, ...change } : x));
    try {
      await api.patch(`${base}/providers/${p.id}`, change);
    } catch (error) {
      toast.error(error);
    }
    void list.refetch();
  }

  let adding = $state(false);
  let editing = $state<Provider>();
  let notify = $state(false);
  let filters = $state<string[]>([]);
  const form = new Form();
  function edit(p: Provider) {
    editing = p;
    notify = p.notify;
    filters = [...p.filters];
  }
  async function save() {
    const p = editing;
    if (!p) return;
    if (
      await form.submit(() =>
        api.patch(`${base}/providers/${p.id}`, { notify, filters: $state.snapshot(filters) }),
      )
    ) {
      editing = undefined;
      void list.refetch();
    }
  }
  async function remove(p: Provider) {
    const ok = await confirm({
      title: `Delete ${p.name}?`,
      message: "Its announcements are deleted and monitors lose the link to it.",
      confirmLabel: "Delete provider",
      danger: true,
    });
    if (!ok) return;
    await api.delete(`${base}/providers/${p.id}`).catch(toast.error);
    editing = undefined;
    void list.refetch();
  }
  const host = (url: string) => url.replace(/^https?:\/\/(www\.)?/, "").replace(/\/$/, "");
</script>

{#snippet now(p: Provider)}
  {#if p.last_error}<StatusDot status="pending" label="Feed not readable" />
    <div class="small muted err">{p.last_error}</div>
  {:else if p.active_incidents}<a
      class="link-quiet"
      href="/providers/announcements?provider={p.id}&state=active"
    >
      <StatusDot status="degraded" label={plural(p.active_incidents, "active incident")} />
    </a>
  {:else if p.upcoming_maintenance}<a
      class="link-quiet"
      href="/providers/announcements?provider={p.id}&kind=maintenance"
    >
      <StatusDot status="maintenance" label={`${p.upcoming_maintenance} planned maintenance`} />
    </a>
  {:else if p.last_fetched_at}<StatusDot status="up" label="No incidents" />{:else}<span class="muted">
      Not read yet
    </span>{/if}
{/snippet}

<PageHeader
  title="Providers"
  description="Follow the announcements of the services you build on, and see them next to your own outages."
>
  {#snippet actions()}
    {#if canWrite}<Button icon="plus" onclick={() => (adding = true)}>Add custom provider</Button>{/if}
  {/snippet}
</PageHeader>

<div class="stack">
  <Tabs label="Providers" items={providerTabs} value="catalogue" />
  <Loadable source={list} what="providers" rows={8}>
    {#snippet children(providers)}
      <div class="row wrap">
        <div class="search">
          <Input
            type="search"
            icon="search"
            placeholder="Search providers"
            aria-label="Search providers"
            bind:value={query}
          />
        </div>
        <Segmented
          label="Show"
          bind:value={show}
          options={[
            { value: "all", label: "All" },
            { value: "subscribed", label: `Subscribed (${providers.filter((p) => p.subscribed).length})` },
            { value: "custom", label: "Custom" },
          ]}
        />
      </div>
      {#if shown.length}
        <Table caption="Providers">
          {#snippet head()}
            <tr>
              <th>Provider</th><th class="wide">Now</th><th class="lg">Feed</th><th class="right lg">
                Read
              </th><th class="md"> Alerts </th><th class="min">Subscribed</th><th></th>
            </tr>
          {/snippet}
          {#each shown as p (p.id)}
            <tr>
              <td>
                <span class="name">{p.name}</span>{#if p.custom}&nbsp;<Badge>Custom</Badge>{/if}
                {#if p.website}<div class="small">
                    <a class="muted website" href={p.website} target="_blank" rel="noopener noreferrer">
                      {host(p.website)}
                    </a>
                  </div>{/if}
                <div class="small narrow">{@render now(p)}</div>
              </td>
              <td class="wide">
                {@render now(p)}
              </td>
              <td class="lg muted">{formatNames[p.format]}</td>
              <td class="right lg min"><TimeAgo at={p.last_fetched_at} never="–" /></td>
              <td class="md">
                {#if p.subscribed}{p.notify ? "On" : "Off"}{#if p.filters.length}<div class="small muted">
                      {p.filters.join(", ")}
                    </div>{/if}{:else}<span class="faint">–</span>{/if}
              </td>
              <td class="min">
                <Switch
                  hideLabel
                  label="Subscribe to {p.name}"
                  checked={p.subscribed}
                  disabled={!canWrite}
                  onchange={(on) => patch(p, { subscribed: on })}
                />
              </td>
              <td class="actions">
                {#if canWrite}<Button
                    size="sm"
                    variant="ghost"
                    disabled={!p.subscribed && !p.custom}
                    onclick={() => edit(p)}
                  >
                    Options
                  </Button>{/if}
              </td>
            </tr>
          {/each}
        </Table>
      {:else}
        <EmptyState
          compact
          title="No provider matches"
          text="You can add any status page, RSS or Atom feed, JSON document or webhook as a custom provider."
        />
      {/if}
    {/snippet}
  </Loadable>
</div>

<CustomProvider bind:open={adding} onsaved={() => list.refetch()} />
<Dialog
  open={editing !== undefined}
  title={editing?.name ?? ""}
  onsubmit={save}
  onclose={() => (editing = undefined)}
>
  {#if editing}
    <div class="stack">
      <Switch
        label="Send alerts"
        help="New incidents and maintenance trigger notification rules for provider events."
        bind:checked={notify}
      />
      <Field
        label="Only about"
        optional
        error={form.errors.filters}
        help="Component or region names, such as GRA or Object Storage. Without an entry, everything counts."
      >
        <TagInput bind:values={filters} placeholder="Add a name" />
      </Field>
    </div>
  {/if}
  {#snippet footer()}
    {#if editing?.custom}<Button variant="danger" onclick={() => editing && remove(editing)}>
        Delete provider
      </Button><span class="grow"></span>{/if}
    <Button onclick={() => (editing = undefined)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>Save</Button>
  {/snippet}
</Dialog>

<style>
  .search {
    flex: 0 1 280px;
  }
  .name {
    font-weight: 550;
  }
  .website {
    display: inline-block;
    padding-block: 3px;
  }
  .err {
    max-width: 34ch;
    overflow-wrap: anywhere;
  }
</style>
