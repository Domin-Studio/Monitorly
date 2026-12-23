<script lang="ts">
  import UptimeBars from "../../charts/UptimeBars.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { clock } from "../../lib/clock.svelte";
  import { latency, plural, time } from "../../lib/format";
  import { live } from "../../lib/live";
  import { route } from "../../lib/location.svelte";
  import { kindName, KINDS, statusRank, target } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Monitor, MonitorGroup, MonitorStatus, Overview } from "../../lib/types";
  import {
    Badge,
    Button,
    Checkbox,
    confirm,
    EmptyState,
    Input,
    Menu,
    Segmented,
    Select,
    SortHeader,
    StatusDot,
    statusLabels,
    Table,
    toast,
  } from "../../ui";
  import GroupsDialog from "./GroupsDialog.svelte";

  const base = session.base;
  const list = new Resource(
    async () => {
      const [monitors, groups] = await Promise.all([
        all<Monitor>(`${base}/monitors`),
        all<MonitorGroup>(`${base}/groups`),
      ]);
      return { monitors, groups: groups.sort((a, b) => a.position - b.position) };
    },
    { collections: ["monitors", "groups"], when: (m) => m.type === "event" },
  );
  // Hourly bars are part of the overview response; they load separately so the list is not held up.
  const overview = new Resource((signal) => api.get<Overview>(`${base}/overview`, undefined, { signal }), {
    every: 300_000,
  });
  const bars = $derived(new Map(overview.data?.monitors.map((m) => [m.id, m.bars])));

  $effect(() =>
    live.onMessage((m) => {
      if (m.type !== "monitor_result" || !list.data) return;
      const monitor = list.data.monitors.find((x) => x.id === m.monitor_id);
      if (!monitor) return;
      const next = {
        ...monitor,
        status: m.status,
        status_since: monitor.status === m.status ? monitor.status_since : m.at,
        last_check_at: m.at,
        last_latency_ms: m.latency_ms,
        last_message: m.message,
      };
      list.data = { ...list.data, monitors: list.data.monitors.map((x) => (x.id === monitor.id ? next : x)) };
    }),
  );

  // Filters live in the address, so a filtered list can be shared and survives going back.
  let search = $state(route.query.get("q") ?? "");
  const status = $derived(route.query.get("status") ?? "");
  const kind = $derived(route.query.get("kind") ?? "");
  const tag = $derived(route.query.get("tag") ?? "");
  const grouped = $derived(route.query.get("view") !== "flat");
  let sort = $state<{ key: "status" | "name" | "latency"; desc: boolean }>({ key: "status", desc: false });
  let selected = $state<string[]>([]);
  let busy = $state(false);
  let groupsOpen = $state(false);
  let collapsed = $state<string[]>([]);

  const canWrite = $derived(session.can("monitors:write"));
  const tags = $derived([...new Set(list.data?.monitors.flatMap((m) => m.tags))].sort());
  const statuses = $derived(
    (["down", "degraded", "maintenance", "pending", "up", "paused"] as MonitorStatus[]).map((s) => ({
      value: s as string,
      label: `${statusLabels[s]} (${list.data?.monitors.filter((m) => m.status === s).length ?? 0})`,
    })),
  );
  const usedKinds = $derived(new Set(list.data?.monitors.map((m) => m.spec.type)));
  const filtered = $derived.by(() => {
    const needle = search.trim().toLowerCase();
    const items = (list.data?.monitors ?? []).filter(
      (m) =>
        (!status || m.status === status) &&
        (!kind || m.spec.type === kind) &&
        (!tag || m.tags.includes(tag)) &&
        (!needle || `${m.name} ${target(m.spec)} ${m.tags.join(" ")}`.toLowerCase().includes(needle)),
    );
    const factor = sort.desc ? -1 : 1;
    return items.sort((a, b) => {
      const byName = a.name.localeCompare(b.name);
      if (sort.key === "name") return byName * factor;
      if (sort.key === "latency")
        return ((a.last_latency_ms ?? Infinity) - (b.last_latency_ms ?? Infinity)) * factor || byName;
      return (statusRank(a.status) - statusRank(b.status)) * factor || byName;
    });
  });
  const sections = $derived.by(() => {
    const groups = list.data?.groups ?? [];
    if (!grouped || !groups.length) return [{ id: "", name: "", items: filtered }];
    return [
      ...groups.map((g) => ({ id: g.id, name: g.name, items: filtered.filter((m) => m.group_id === g.id) })),
      {
        id: "none",
        name: "Without group",
        items: filtered.filter((m) => !groups.some((g) => g.id === m.group_id)),
      },
    ].filter((s) => s.items.length);
  });
  const isFiltered = $derived(Boolean(search || status || kind || tag));
  const chosen = $derived(filtered.filter((m) => selected.includes(m.id)));

  const HOUR = 3_600_000;
  const barItems = (m: Monitor) => {
    const values = bars.get(m.id) ?? Array.from({ length: 24 }, () => null);
    return values.map((pct, i) => {
      const start = clock.now - (values.length - i) * HOUR;
      return { pct, label: `${time(start)} to ${time(start + HOUR)}` };
    });
  };

  async function bulk(label: string, action: (m: Monitor) => Promise<unknown>) {
    busy = true;
    const results = await Promise.allSettled(chosen.map(action));
    const failed = results.filter((r) => r.status === "rejected");
    busy = false;
    if (failed.length)
      toast.error(`${failed.length} of ${results.length} failed: ${(failed[0].reason as Error).message}`);
    else toast.success(`${plural(results.length, "monitor")} ${label}.`);
    selected = [];
    void list.refetch();
  }
  async function removeChosen() {
    const ok = await confirm({
      title: `Delete ${plural(chosen.length, "monitor")}?`,
      message: "Their results, uptime history and heartbeat tokens are deleted too. This cannot be undone.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (ok) await bulk("deleted", (m) => api.delete(`${base}/monitors/${m.id}`));
  }
  const toggle = (id: string, on: boolean) =>
    (selected = on ? [...selected, id] : selected.filter((x) => x !== id));
</script>

<PageHeader title="Monitors">
  {#snippet actions()}
    {#if canWrite}
      <Button icon="folder" onclick={() => (groupsOpen = true)}>Groups</Button>
      <Button variant="primary" icon="plus" href="/monitors/new">Create monitor</Button>
    {/if}
  {/snippet}
</PageHeader>

<Loadable source={list} what="monitors" rows={10}>
  {#snippet children(data)}
    {#if data.monitors.length === 0}
      <EmptyState
        art="no-monitors"
        title="No monitors yet"
        text="A monitor checks one thing on a schedule: a website, an API, a port, a certificate, a database or a cron job."
      >
        {#if canWrite}<Button variant="primary" href="/monitors/new">Create monitor</Button>{/if}
      </EmptyState>
    {:else}
      <div class="filters">
        <div class="search">
          <Input
            type="search"
            icon="search"
            placeholder="Search name, target or tag"
            aria-label="Search monitors"
            bind:value={search}
            oninput={() => route.setQuery({ q: search })}
          />
        </div>
        <div class="select">
          <Select
            aria-label="Status"
            value={status}
            options={[{ value: "", label: "Any status" }, ...statuses]}
            onchange={(v) => route.setQuery({ status: v })}
          />
        </div>
        <div class="select">
          <Select
            aria-label="Type"
            value={kind}
            options={[
              { value: "", label: "Any type" },
              ...KINDS.filter((k) => usedKinds.has(k.kind)).map((k) => ({
                value: k.kind as string,
                label: k.name,
              })),
              ...(usedKinds.has("plugin") ? [{ value: "plugin", label: "Plugin" }] : []),
            ]}
            onchange={(v) => route.setQuery({ kind: v })}
          />
        </div>
        {#if tags.length}
          <div class="select">
            <Select
              aria-label="Tag"
              value={tag}
              options={[{ value: "", label: "Any tag" }, ...tags.map((t) => ({ value: t, label: t }))]}
              onchange={(v) => route.setQuery({ tag: v })}
            />
          </div>
        {/if}
        <span class="grow"></span>
        {#if data.groups.length}
          <Segmented
            label="View"
            value={grouped ? "grouped" : "flat"}
            options={[
              { value: "grouped", label: "Grouped" },
              { value: "flat", label: "List" },
            ]}
            onchange={(v) => route.setQuery({ view: v === "flat" ? "flat" : null })}
          />
        {/if}
      </div>

      {#if chosen.length}
        <div class="bulk" role="region" aria-label="Selected monitors">
          <strong class="num">{chosen.length} selected</strong>
          <Button
            size="sm"
            icon="pause"
            disabled={busy}
            onclick={() => bulk("paused", (m) => api.post(`${base}/monitors/${m.id}/pause`))}
          >
            Pause
          </Button>
          <Button
            size="sm"
            icon="play"
            disabled={busy}
            onclick={() => bulk("resumed", (m) => api.post(`${base}/monitors/${m.id}/resume`))}
          >
            Resume
          </Button>
          <Menu
            label="Move to group"
            placement="bottom-start"
            items={[
              ...data.groups.map((g) => ({ id: g.id as string | null, name: g.name })),
              { id: null, name: "Without group" },
            ].map((g) => ({
              label: g.name,
              onselect: () =>
                void bulk(`moved to ${g.name}`, (m) =>
                  api.patch(`${base}/monitors/${m.id}`, { group_id: g.id }),
                ),
            }))}
          >
            {#snippet trigger(props)}<Button size="sm" icon="folder" disabled={busy} {...props}>
                Move
              </Button>{/snippet}
          </Menu>
          <Button size="sm" icon="trash" disabled={busy} onclick={removeChosen}>Delete</Button>
          <span class="grow"></span>
          <Button size="sm" variant="ghost" onclick={() => (selected = [])}>Clear selection</Button>
        </div>
      {/if}

      {#if filtered.length === 0}
        <EmptyState
          art="no-search-results"
          title="No monitor matches"
          text="Change or clear the filters to see the others."
        >
          <Button
            onclick={() => {
              search = "";
              route.setQuery({ q: null, status: null, kind: null, tag: null });
            }}
          >
            Clear filters
          </Button>
        </EmptyState>
      {:else}
        <Table caption="Monitors">
          {#snippet head()}
            <tr>
              {#if canWrite}
                <th class="min pick">
                  <Checkbox
                    aria-label="Select all shown monitors"
                    checked={chosen.length === filtered.length}
                    indeterminate={chosen.length > 0 && chosen.length < filtered.length}
                    onchange={(on) => (selected = on ? filtered.map((m) => m.id) : [])}
                  />
                </th>
              {/if}
              <SortHeader label="Status" key="status" class="min" bind:sort />
              <SortHeader label="Name" key="name" bind:sort />
              <th class="lg">Type</th>
              <th class="md bars">Last 24 hours</th>
              <SortHeader label="Response" key="latency" class="right" bind:sort />
              <th class="right lg">Checked</th>
            </tr>
          {/snippet}
          {#each sections as section (section.id)}
            {#if section.name}
              <tr class="group">
                <td colspan={canWrite ? 7 : 6}>
                  <button
                    type="button"
                    aria-expanded={!collapsed.includes(section.id)}
                    onclick={() =>
                      (collapsed = collapsed.includes(section.id)
                        ? collapsed.filter((x) => x !== section.id)
                        : [...collapsed, section.id])}
                  >
                    {section.name}
                    <span class="num faint">{section.items.length}</span>
                    {#if section.items.some((m) => m.status === "down")}
                      <StatusDot
                        status="down"
                        label="{section.items.filter((m) => m.status === 'down').length} down"
                      />
                    {/if}
                  </button>
                </td>
              </tr>
            {/if}
            {#if !collapsed.includes(section.id)}
              {#each section.items as m (m.id)}
                <tr class="clickable">
                  {#if canWrite}
                    <td class="min pick">
                      <Checkbox
                        aria-label="Select {m.name}"
                        checked={selected.includes(m.id)}
                        onchange={(on) => toggle(m.id, on)}
                      />
                    </td>
                  {/if}
                  <td class="min"><StatusDot status={m.status} label /></td>
                  <td class="name">
                    <div class="row">
                      <a class="cover truncate" href="/monitors/{m.id}">{m.name}</a>
                      {#each m.tags.slice(0, 2) as t (t)}<span class="tag"><Badge>{t}</Badge></span>{/each}
                    </div>
                    <div class="sub truncate small">
                      {#if ["down", "degraded"].includes(m.status) && m.last_message}{m.last_message}{:else}{target(
                          m.spec,
                        )}{/if}
                    </div>
                  </td>
                  <td class="lg muted min">{kindName(m.spec.type)}</td>
                  <td class="md bars"><UptimeBars bars={barItems(m)} label="{m.name}, last 24 hours" /></td>
                  <td class="right min">{latency(m.last_latency_ms)}</td>
                  <td class="right lg min muted"><TimeAgo at={m.last_check_at} /></td>
                </tr>
              {/each}
            {/if}
          {/each}
        </Table>
        <p class="faint small count">
          {isFiltered
            ? `${filtered.length} of ${plural(data.monitors.length, "monitor")}`
            : plural(data.monitors.length, "monitor")}
        </p>
      {/if}
    {/if}
    <GroupsDialog bind:open={groupsOpen} groups={data.groups} onchange={() => list.refetch()} />
  {/snippet}
</Loadable>

<style>
  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    margin-bottom: var(--sp-3);
  }
  .search {
    flex: 0 1 280px;
    min-width: 200px;
  }
  .select {
    width: 156px;
  }
  .bulk {
    position: sticky;
    top: 0;
    z-index: 5;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    margin-bottom: var(--sp-2);
    padding: 7px 10px;
    border-radius: var(--radius);
    background: var(--accent-soft);
  }
  .bulk strong {
    margin-right: var(--sp-2);
    font-weight: 600;
  }
  .pick {
    padding-right: 6px;
  }
  td.pick {
    position: relative;
    z-index: 1;
  }
  .name {
    max-width: 0;
    width: 38%;
  }
  .name a {
    color: var(--text);
    font-weight: 550;
  }
  .sub {
    color: var(--text-2);
    line-height: 1.35;
  }
  .bars {
    min-width: 190px;
    width: 26%;
  }
  .group td {
    height: 40px;
    padding-top: 14px;
  }
  .group button {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    padding: 0;
    border: 0;
    background: none;
    font-weight: 600;
    cursor: pointer;
  }
  .group button :global(.status) {
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .count {
    padding-top: var(--sp-3);
  }
  @media (max-width: 760px) {
    .name {
      width: 60%;
    }
    .search {
      flex-basis: 100%;
    }
    .select {
      flex: 1;
      width: auto;
      min-width: 110px;
    }
    .tag {
      display: none;
    }
  }
</style>
