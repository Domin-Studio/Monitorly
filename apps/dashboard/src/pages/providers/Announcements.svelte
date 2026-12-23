<script lang="ts">
  import PageHeader from "../../components/PageHeader.svelte";
  import { all } from "../../lib/api";
  import { dayHeading, sameDay } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { route } from "../../lib/location.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Provider, ProviderIncident } from "../../lib/types";
  import { Button, EmptyState, Segmented, Select, Skeleton, Tabs, toast } from "../../ui";
  import AnnouncementItem from "./AnnouncementItem.svelte";
  import { providerTabs } from "./tabs";

  const providers = new Resource(() => all<Provider>(`${session.base}/providers`), {
    collections: ["providers"],
  });
  const provider = $derived(route.query.get("provider") ?? "");
  const state_ = $derived(route.query.get("state") ?? "");
  const kind = $derived(route.query.get("kind") ?? "");
  const list = new PagedList<ProviderIncident>(
    () => ({
      path: `${session.base}/provider-incidents`,
      query: { provider, state: state_, kind, subscribed: provider ? null : true },
    }),
    { limit: 30, collections: ["providers"] },
  );
  const names = $derived(new Map((providers.data ?? []).map((p) => [p.id, p.name])));
  $effect(() => {
    if (list.error && list.loaded) toast.error(list.error);
  });
</script>

<PageHeader title="Providers" />
<div class="stack">
  <Tabs label="Providers" items={providerTabs} value="announcements" />
  <div class="row wrap filters">
    <div class="provider">
      <Select
        aria-label="Provider"
        value={provider}
        options={[
          { value: "", label: "All subscribed providers" },
          ...(providers.data ?? [])
            .filter((p) => p.subscribed || p.id === provider)
            .map((p) => ({ value: p.id, label: p.name })),
        ]}
        onchange={(v) => route.setQuery({ provider: v || null })}
      />
    </div>
    <Segmented
      label="Kind"
      value={kind}
      options={[
        { value: "", label: "All" },
        { value: "incident", label: "Incidents" },
        { value: "maintenance", label: "Maintenance" },
      ]}
      onchange={(v) => route.setQuery({ kind: v || null })}
    />
    <Segmented
      label="State"
      value={state_}
      options={[
        { value: "", label: "Any state" },
        { value: "active", label: "Active" },
        { value: "scheduled", label: "Scheduled" },
        { value: "resolved", label: "Resolved" },
      ]}
      onchange={(v) => route.setQuery({ state: v || null })}
    />
  </div>

  {#if !list.loaded && list.error}
    <EmptyState title="Announcements could not be loaded" text={list.error.message}>
      <Button onclick={() => list.refetch()}>Try again</Button>
    </EmptyState>
  {:else if !list.loaded}
    <Skeleton height={320} />
  {:else if !list.items.length}
    <EmptyState
      title="Nothing to show"
      text={kind || state_ || provider
        ? "No announcement matches these filters."
        : "Subscribe to the providers you depend on. Their incidents and maintenance then appear here."}
    >
      {#if !(kind || state_ || provider)}<Button href="/providers">Open the catalogue</Button>{/if}
    </EmptyState>
  {:else}
    <div>
      {#each list.items as item, i (item.id)}
        {#if i === 0 || !sameDay(item.starts_at, list.items[i - 1].starts_at)}<h2 class="day">
            {dayHeading(item.starts_at)}
          </h2>{/if}
        <AnnouncementItem {item} provider={names.get(item.provider_id)} />
      {/each}
    </div>
    {#if list.cursor}<div>
        <Button loading={list.loading} onclick={() => list.more()}>Load more</Button>
      </div>{/if}
  {/if}
</div>

<style>
  .filters {
    gap: var(--sp-3);
  }
  .provider {
    width: 240px;
  }
  .day {
    padding-top: var(--sp-5);
    font-size: var(--fs-md);
  }
  .day:first-child {
    padding-top: 0;
  }
</style>
