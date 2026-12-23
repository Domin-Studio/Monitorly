<script lang="ts">
  import LineChart, { type ChartRange } from "../../charts/LineChart.svelte";
  import UptimeBars from "../../charts/UptimeBars.svelte";
  import DaysBadge from "../../components/DaysBadge.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { clock } from "../../lib/clock.svelte";
  import { calendarDate, dateTime, duration, latency, percent, plural } from "../../lib/format";
  import { live } from "../../lib/live";
  import { go, route } from "../../lib/location.svelte";
  import { kindName, target } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { outageRanges, toChart } from "../../lib/series";
  import { session } from "../../lib/session.svelte";
  import type {
    DayUptime,
    LocationState,
    Monitor,
    ProviderIncident,
    Series,
    UptimeByDays,
  } from "../../lib/types";
  import {
    Badge,
    Button,
    Callout,
    confirm,
    Menu,
    Segmented,
    Select,
    Skeleton,
    StatusDot,
    Table,
    Tabs,
    toast,
  } from "../../ui";
  import ConfigTab from "./ConfigTab.svelte";
  import HeartbeatsTab from "./HeartbeatsTab.svelte";
  import OutagesTab from "./OutagesTab.svelte";
  import ResultsTab from "./ResultsTab.svelte";
  import RulesTab from "./RulesTab.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const base = $derived(`${session.base}/monitors/${id}`);
  const DAY = 86_400_000;
  const canWrite = $derived(session.can("monitors:write"));

  const mine = (m: { type: string }) =>
    ("monitor_id" in m && m.monitor_id === id) ||
    ("event" in m && (m.event as { monitor?: { id: string } }).monitor?.id === id);
  const monitor = new Resource((signal) => api.get<Monitor>(base, undefined, { signal }), {
    collections: ["monitors"],
    when: (m) => m.type === "event" && mine(m),
  });
  const uptime = new Resource((signal) => api.get<UptimeByDays>(`${base}/uptime`, undefined, { signal }), {
    when: (m) => m.type === "event" && mine(m),
    every: 300_000,
  });
  const days = new Resource((signal) => api.get<DayUptime[]>(`${base}/days`, { days: 90 }, { signal }), {
    when: (m) => m.type === "event" && mine(m),
  });
  const locations = new Resource(() => all<LocationState>(`${base}/locations`), {
    when: (m) => m.type === "monitor_result" && mine(m),
  });
  const provider = new Resource(() => all<ProviderIncident>(`${base}/provider-incidents`), {
    collections: ["providers"],
  });

  const spans = { "24h": DAY, "7d": 7 * DAY, "30d": 30 * DAY, "90d": 90 * DAY };
  const range = $derived(
    (route.query.get("range") ?? "24h") in spans
      ? ((route.query.get("range") ?? "24h") as keyof typeof spans)
      : "24h",
  );
  let location = $state("");
  const series = new Resource(
    async (signal) => {
      const to = Date.now();
      const from = to - spans[range];
      const data = await api.get<Series>(`${base}/series`, { from, to, location }, { signal });
      return { ...data, from, to };
    },
    { every: 60_000 },
  );

  $effect(() =>
    live.onMessage((m) => {
      if (m.type !== "monitor_result" || m.monitor_id !== id || !monitor.data) return;
      const old = monitor.data;
      monitor.data = {
        ...old,
        status: m.status,
        status_since: old.status === m.status ? old.status_since : m.at,
        last_check_at: m.at,
        last_latency_ms: m.latency_ms,
        last_message: m.message,
      };
    }),
  );

  const ranges = $derived<ChartRange[]>([
    ...outageRanges(series.data?.points ?? [], series.data?.bucket_ms ?? 1).map((r) => ({
      ...r,
      tone: "down" as const,
      label: "Down",
    })),
    ...(provider.data ?? []).map((p) => ({
      from: p.starts_at,
      to: p.ends_at,
      tone: p.kind === "maintenance" ? ("maintenance" as const) : ("provider" as const),
      label: `Provider: ${p.title}`,
    })),
  ]);
  const visibleProvider = $derived(
    (provider.data ?? []).filter((p) => p.state !== "resolved" || p.starts_at > (series.data?.from ?? 0)),
  );
  const passive = $derived(monitor.data?.spec.type === "heartbeat");
  const measures = $derived((series.data?.points ?? []).some((p) => p.avg_ms !== null));

  type Tab = "outages" | "results" | "heartbeats" | "rules" | "config";
  const tabs = $derived<{ id: Tab; label: string }[]>([
    { id: "outages", label: "Outages" },
    passive ? { id: "heartbeats", label: "Heartbeats" } : { id: "results", label: "Results" },
    { id: "rules", label: "Notifications" },
    { id: "config", label: "Configuration" },
  ]);
  const tab = $derived(tabs.find((t) => t.id === route.query.get("tab"))?.id ?? "outages");

  let busy = $state(false);
  async function act(action: () => Promise<unknown>, message?: string) {
    busy = true;
    try {
      await action();
      if (message) toast.success(message);
      await monitor.refetch();
    } catch (error) {
      toast.error(error);
    } finally {
      busy = false;
    }
  }
  async function remove(m: Monitor) {
    const ok = await confirm({
      title: `Delete ${m.name}?`,
      message: "Its results and uptime history are deleted too. This cannot be undone.",
      confirmLabel: "Delete monitor",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.delete(base);
      toast.success(`${m.name} deleted.`);
      await go("/monitors");
    } catch (error) {
      toast.error(error);
    }
  }
  async function duplicate(m: Monitor) {
    try {
      const { id: _, name, description, group_id, tags, spec, settings } = m;
      // References to vault entries of the original keep working, so credentials do not have to be retyped.
      const copy = await api.post<{ monitor: Monitor }>(`${session.base}/monitors`, {
        name: `${name} (copy)`,
        description,
        group_id,
        tags,
        spec,
        settings,
        enabled: false,
      });
      toast.success("Copied. The copy is paused until you resume it.");
      await go(`/monitors/${copy.monitor.id}/edit`);
    } catch (error) {
      toast.error(error);
    }
  }
</script>

<Loadable source={monitor} what="the monitor">
  {#snippet children(m)}
    <PageHeader title={m.name} parent={{ label: "Monitors", href: "/monitors" }}>
      {#snippet meta()}{#each m.tags as tag (tag)}<Badge>{tag}</Badge>{/each}{/snippet}
      {#snippet actions()}
        {#if canWrite}
          {#if passive}
            <Button icon="code" href="/heartbeats/{id}">Integration</Button>
          {:else}
            <Button
              icon="refresh"
              disabled={busy || !m.enabled}
              onclick={() => act(() => api.post(`${base}/check`), "Check started.")}
            >
              Check now
            </Button>
          {/if}
          {#if m.enabled}
            <Button
              icon="pause"
              disabled={busy}
              onclick={() =>
                act(() => api.post(`${base}/pause`), "Paused. No checks run and no alerts are sent.")}
            >
              Pause
            </Button>
          {:else}
            <Button
              icon="play"
              variant="primary"
              disabled={busy}
              onclick={() => act(() => api.post(`${base}/resume`), "Resumed.")}
            >
              Resume
            </Button>
          {/if}
          <Button icon="edit" href="/monitors/{id}/edit">Edit</Button>
          <Menu
            label="More actions"
            items={[
              ...(passive
                ? []
                : [{ label: "Duplicate", icon: "copy" as const, onselect: () => void duplicate(m) }]),
              { label: "Report an incident", icon: "incident", href: `/incidents/new?monitor=${id}` },
              "separator",
              { label: "Delete", icon: "trash", danger: true, onselect: () => void remove(m) },
            ]}
          />
        {/if}
      {/snippet}
    </PageHeader>

    <div class="stack loose">
      <div class="top">
        <div class="state">
          <p class="status"><StatusDot status={m.status} size={14} label /></p>
          <p>
            {#if m.status === "pending"}
              {passive
                ? "Waiting for the first heartbeat. The schedule starts once it arrives."
                : "Waiting for the first result."}
            {:else}
              for {duration(clock.now - m.status_since)}{#if m.last_message}<span class="muted">
                  , {m.last_message}
                </span>{/if}
            {/if}
          </p>
          <p class="muted small target">
            <span>{kindName(m.spec.type)}</span>
            {#if m.spec.type === "http"}<a
                class="mono"
                href={m.spec.url.includes("{{") ? undefined : m.spec.url}
                target="_blank"
                rel="noopener noreferrer"
              >
                {target(m.spec)}
              </a>
            {:else}<span class="mono">{target(m.spec)}</span>{/if}
          </p>
        </div>
        <dl>
          {#if m.last_latency_ms !== null}<div>
              <dt>Response</dt>
              <dd class="num">{latency(m.last_latency_ms)}</dd>
            </div>{/if}
          <div>
            <dt>{passive ? "Last heartbeat" : "Last check"}</dt>
            <dd><TimeAgo at={m.last_check_at} /></dd>
          </div>
          {#if m.last_details?.cert_expires_at}<div>
              <dt>Certificate</dt>
              <dd><DaysBadge at={m.last_details.cert_expires_at} /></dd>
            </div>{/if}
          {#if m.last_details?.domain_expires_at}<div>
              <dt>Registration</dt>
              <dd><DaysBadge at={m.last_details.domain_expires_at} warn={30} /></dd>
            </div>{/if}
        </dl>
      </div>

      {#if m.description}<p class="notes">{m.description}</p>{/if}

      {#each visibleProvider.filter((p) => p.state === "active") as p (p.id)}
        <Callout tone="warning" title="The provider reports: {p.title}">
          Since {dateTime(p.starts_at)}{p.regions.length ? `, ${p.regions.join(", ")}` : ""}. This is context
          only and does not change the status.
          {#if p.url}<a href={p.url} target="_blank" rel="noopener noreferrer">Announcement</a>{/if}
        </Callout>
      {/each}

      <Section title="Uptime">
        <div class="uptime">
          <table>
            <caption class="sr-only">Uptime by period</caption>
            <thead><tr><th>Period</th><th>Uptime</th><th>Downtime</th></tr></thead>
            <tbody>
              {#each [["1", "24 hours"], ["7", "7 days"], ["30", "30 days"], ["90", "90 days"]] as const as [key, label] (key)}
                {const stats = $derived(uptime.data?.[key])}
                <tr>
                  <th scope="row">{label}</th>
                  <td><strong>{percent(stats?.uptime_pct)}</strong></td>
                  <td class="muted">
                    {stats?.uptime_pct == null
                      ? "–"
                      : stats.downtime_ms
                        ? `${duration(stats.downtime_ms)} in ${plural(stats.outages, "outage")}`
                        : "None"}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
          <div class="days">
            {#if days.data}
              <UptimeBars
                interactive
                height={56}
                label="Uptime per day, last 90 days"
                bars={days.data.map((d) => ({
                  label: calendarDate(d.date),
                  pct: d.uptime_pct,
                  downtimeMs: d.downtime_ms,
                }))}
              />
              <div class="ends small faint"><span>{days.data.length} days ago</span><span>Today</span></div>
            {:else}<Skeleton height={56} />{/if}
          </div>
        </div>
      </Section>

      {#if !passive && (measures || series.loading || ranges.length)}
        <Section title="Response time">
          {#snippet actions()}
            {#if (locations.data?.length ?? 0) > 1}
              <div class="location">
                <Select
                  size="sm"
                  aria-label="Location"
                  bind:value={location}
                  options={[
                    { value: "", label: "All locations" },
                    ...(locations.data ?? []).map((l) => ({ value: l.location, label: l.location_name })),
                  ]}
                />
              </div>
            {/if}
            <Segmented
              size="sm"
              label="Period"
              value={range}
              options={[
                { value: "24h", label: "24 h" },
                { value: "7d", label: "7 d" },
                { value: "30d", label: "30 d" },
                { value: "90d", label: "90 d" },
              ]}
              onchange={(v) => route.setQuery({ range: v === "24h" ? null : v })}
            />
          {/snippet}
          {#if series.data}
            <LineChart
              label="Response time of {m.name}"
              series={[{ name: "Average", points: toChart(series.data.points) }]}
              from={series.data.from}
              to={series.data.to}
              bucketMs={series.data.bucket_ms}
              format={latency}
              height={240}
              {ranges}
              threshold={m.settings.latency_warn_ms
                ? {
                    value: m.settings.latency_warn_ms,
                    label: `Degraded above ${latency(m.settings.latency_warn_ms)}`,
                  }
                : undefined}
              busy={series.loading}
            />
            <p class="faint small key">
              The band spans the fastest and slowest check in each interval.
              {#if ranges.some((r) => r.tone === "down")}Red areas are outages.{/if}
              {#if ranges.some((r) => r.tone !== "down")}Grey areas with a top marker are provider
                announcements.{/if}
            </p>
          {:else}<Skeleton height={240} />{/if}
        </Section>
      {/if}

      {#if !passive && (locations.data?.length ?? 0) > 1}
        <Section title="Locations">
          <Table caption="State per location" dense>
            {#snippet head()}
              <tr>
                <th>Location</th><th>Status</th><th class="right">Response</th><th class="md">Message</th><th
                  class="right"
                >
                  Checked
                </th>
              </tr>
            {/snippet}
            {#each locations.data ?? [] as l (l.location)}
              <tr>
                <td>{l.location_name}</td>
                <td><StatusDot status={l.status} label /></td>
                <td class="right">{latency(l.last_latency_ms)}</td>
                <td class="md muted">
                  {l.last_message}{l.consecutive_failures > 1
                    ? `, ${l.consecutive_failures} times in a row`
                    : ""}
                </td>
                <td class="right min muted"><TimeAgo at={l.last_check_at} /></td>
              </tr>
            {/each}
          </Table>
        </Section>
      {/if}

      <div class="stack">
        <Tabs
          label="Details"
          items={tabs}
          value={tab}
          onchange={(v) => route.setQuery({ tab: v === "outages" ? null : v })}
        />
        {#if tab === "outages"}<OutagesTab {base} providers={provider.data ?? []} />
        {:else if tab === "results"}<ResultsTab {base} {id} locations={locations.data ?? []} />
        {:else if tab === "heartbeats"}<HeartbeatsTab {base} />
        {:else if tab === "rules"}<RulesTab monitor={m} />
        {:else}<ConfigTab monitor={m} />{/if}
      </div>
    </div>
  {/snippet}
</Loadable>

<style>
  .top {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--sp-4) var(--sp-7);
  }
  .state {
    min-width: 0;
    flex: 1 1 320px;
  }
  .status {
    font-size: var(--fs-2xl);
    font-weight: 620;
    letter-spacing: -0.02em;
    line-height: 1.3;
  }
  .status :global(.status) {
    gap: 11px;
  }
  .target {
    display: flex;
    flex-wrap: wrap;
    gap: 0 12px;
    margin-top: 2px;
    overflow-wrap: anywhere;
  }
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-3) var(--sp-6);
    padding-top: 6px;
  }
  dt {
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  dd {
    font-weight: 600;
  }
  .notes {
    max-width: 80ch;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .uptime {
    display: grid;
    grid-template-columns: minmax(300px, 2fr) minmax(0, 3fr);
    gap: var(--sp-4) var(--sp-7);
    align-items: end;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    font-variant-numeric: tabular-nums;
  }
  thead {
    position: absolute;
    clip-path: inset(50%);
  }
  tbody th {
    font-weight: 400;
    color: var(--text-2);
    text-align: left;
  }
  tbody :is(th, td) {
    padding: 5px 14px 5px 0;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }
  tbody tr:last-child :is(th, td) {
    border-bottom: 0;
  }
  td strong {
    font-weight: 600;
  }
  .ends {
    display: flex;
    justify-content: space-between;
    padding-top: 4px;
  }
  .location {
    width: 170px;
  }
  .key {
    padding-top: 2px;
  }
  @media (max-width: 960px) {
    .uptime {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
