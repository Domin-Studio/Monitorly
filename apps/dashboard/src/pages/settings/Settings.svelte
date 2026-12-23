<script lang="ts">
  import { go } from "../../lib/location.svelte";
  import { session } from "../../lib/session.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { EmptyState, Select, Skeleton } from "../../ui";
  import { settingsNav } from "./nav";

  interface Props {
    tab?: string;
  }
  let { tab = "profile" }: Props = $props();
  const entries = $derived(
    settingsNav.filter(
      (e) =>
        (!e.scope || session.can(e.scope)) &&
        (!e.admin || session.user?.instance_admin) &&
        (e.personal || session.org),
    ),
  );
  const current = $derived(entries.find((e) => e.id === tab));
  const groups = $derived([...new Set(entries.map((e) => e.group))]);
</script>

<PageHeader title="Settings" />
<div class="layout">
  <nav aria-label="Settings">
    {#each groups as group (group)}
      <div class="group">{group}</div>
      {#each entries.filter((e) => e.group === group) as e (e.id)}
        <a href="/settings/{e.id}" aria-current={e.id === tab ? "page" : undefined}>{e.label}</a>
      {/each}
    {/each}
  </nav>
  <div class="mobile">
    <Select
      aria-label="Settings section"
      value={tab}
      options={entries.map((e) => ({ value: e.id, label: e.label, group: e.group }))}
      onchange={(v) => go(`/settings/${v}`)}
    />
  </div>
  <div class="content">
    {#if current}
      {#key current.id}
        {#await current.load()}
          <Skeleton height={240} />
        {:then module}
          <module.default />
        {:catch}
          <EmptyState
            title="This page could not be loaded"
            text="Check your connection and reload the page. If Monitorly was updated a moment ago, reloading is enough."
          />
        {/await}
      {/key}
    {:else}
      <EmptyState
        title="Not available"
        text="This page does not exist, or your role does not allow you to open it."
      />
    {/if}
  </div>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: 170px minmax(0, 1fr);
    gap: var(--sp-7);
    align-items: start;
  }
  nav {
    position: sticky;
    top: var(--sp-5);
    display: grid;
  }
  .group {
    padding: 14px 10px 4px;
    font-size: var(--fs-sm);
    color: var(--text-3);
  }
  .group:first-child {
    padding-top: 0;
  }
  nav a {
    padding: 5px 10px;
    border-radius: var(--radius);
    color: var(--text-2);
  }
  nav a:hover {
    background: var(--surface-hover);
    color: var(--text);
    text-decoration: none;
  }
  nav a[aria-current] {
    background: var(--surface-2);
    color: var(--text);
    font-weight: 600;
  }
  .content {
    max-width: 1000px;
    min-width: 0;
  }
  .mobile {
    display: none;
  }
  @media (max-width: 900px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
      gap: var(--sp-5);
    }
    nav {
      display: none;
    }
    .mobile {
      display: block;
    }
  }
</style>
