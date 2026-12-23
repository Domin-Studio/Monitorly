<script lang="ts">
  import BarChart from "../../charts/BarChart.svelte";
  import LineChart from "../../charts/LineChart.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import { all, api, withQuery } from "../../lib/api";
  import {
    calendarDate,
    date,
    duration,
    fromLocalInput,
    latency,
    number,
    percent,
    plural,
    toLocalInput,
  } from "../../lib/format";
  import { route } from "../../lib/location.svelte";
  import { failureNames } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { bucketOf, outageRanges, toChart } from "../../lib/series";
  import { session } from "../../lib/session.svelte";
  import type { Analytics, Monitor, MonitorGroup } from "../../lib/types";
  import {
    Button,
    Callout,
    EmptyState,
    Field,
    Input,
    Popover,
    Segmented,
    Select,
    Skeleton,
    SortHeader,
    Table,
  } from "../../ui";
  import Delta from "./Delta.svelte";

  const DAY = 86_400_000;
  const base = session.base;
  const spans = { "24h": DAY, "7d": 7 * DAY, "30d": 30 * DAY, "90d": 90 * DAY, "365d": 365 * DAY };
  type Span = keyof typeof spans | "custom";
  const range = $derived((route.query.get("range") ?? "30d") as Span);
  const filter = $derived(route.query.get("filter") ?? "");
  const day = (text: string | null) => (text ? fromLocalInput(`${text}T00:00`) : null);
  const customFrom = $derived(day(route.query.get("from")));
  const customTo = $derived(day(route.query.get("to")));

  const choices = new Resource(async () => {
    const [monitors, groups] = await Promise.all([
      all<Monitor>(`${base}/monitors`),
      all<MonitorGroup>(`${base}/groups`),
    ]);
    return { monitors, groups };
  });
  function bounds() {
    if (range === "custom" && customFrom !== null && customTo !== null && customFrom <= customTo)
      return { from: customFrom, to: Math.min(Date.now(), customTo + DAY) };
    const to = Date.now();
    return { from: to - (range in spans ? spans[range as keyof typeof spans] : spans["30d"]), to };
  }
  const target = $derived(
    filter.startsWith("group:") ? { group: filter.slice(6) } : { monitor: filter || null },
  );
  const source = new Resource(async (signal) => {
    const b = bounds();
    return { ...b, ...(await api.get<Analytics>(`${base}/analytics`, { ...b, ...target }, { signal })) };
  });

  type Key = "name" | "uptime" | "outages" | "downtime" | "avg" | "provider";
  let sort = $state<{ key: Key; desc: boolean }>({ key: "uptime", desc: false });
  const rows = $derived(
    [...(source.data?.monitors ?? [])].sort((a, b) => {
      const value = (m: Analytics["monitors"][number]) =>
        ({
          name: m.name.toLowerCase(),
          uptime: m.stats.uptime_pct ?? 101,
          outages: m.stats.outages,
          downtime: m.stats.downtime_ms,
          avg: m.stats.avg_ms ?? -1,
          provider: m.provider_downtime_ms,
        })[sort.key];
      const [x, y] = [value(a), value(b)];
      return (x < y ? -1 : x > y ? 1 : a.name.localeCompare(b.name)) * (sort.desc ? -1 : 1);
    }),
  );
  const diff = (now: number | null, before: number | null) =>
    now === null || before === null ? null : now - before;
  const providerDowntime = $derived(
    (source.data?.monitors ?? []).reduce((sum, m) => sum + m.provider_downtime_ms, 0),
  );

  let picking = $state(false);
  let from = $state(toLocalInput(Date.now() - 30 * DAY).slice(0, 10));
  let to = $state(toLocalInput(Date.now()).slice(0, 10));
  let dataset = $state<"summary" | "series" | "outages" | "results">("summary");
  let format = $state<"csv" | "json">("csv");
  const datasets = {
    summary: "Summary per monitor",
    series: "Measurements over time",
    outages: "Outages",
    results: "Every single check",
  };
</script>

<PageHeader title="Analytics">
  {#snippet actions()}
    <Popover label="Export" placement="bottom-end">
      {#snippet trigger(props)}<Button icon="download" {...props}>Export</Button>{/snippet}
      {#snippet children(close)}
        <div class="stack export">
          <Field label="Data">
            <Select
              bind:value={dataset}
              options={Object.entries(datasets).map(([value, label]) => ({
                value: value as typeof dataset,
                label,
              }))}
            />
          </Field>
          <Field label="Format" group>
            <Segmented
              label="Format"
              bind:value={format}
              options={[
                { value: "csv", label: "CSV" },
                { value: "json", label: "JSON" },
              ]}
            />
          </Field>
          <p class="muted small">
            {source.data
              ? `${date(source.data.from)} to ${date(source.data.to)}, with the current filter.`
              : ""}
          </p>
          <Button
            variant="primary"
            full
            href={withQuery(`/api/v1${base}/analytics/export`, {
              format,
              dataset,
              from: source.data?.from,
              to: source.data?.to,
              ...target,
            })}
            download=""
            onclick={close}
          >
            Download
          </Button>
        </div>
      {/snippet}
    </Popover>
  {/snippet}
</PageHeader>

<div class="row wrap filters">
  <Segmented
    label="Period"
    value={range}
    options={[
      { value: "24h", label: "24 h" },
      { value: "7d", label: "7 d" },
      { value: "30d", label: "30 d" },
      { value: "90d", label: "90 d" },
      { value: "365d", label: "1 year" },
    ]}
    onchange={(v) => route.setQuery({ range: v === "30d" ? null : v, from: null, to: null })}
  />
  <Popover bind:open={picking} label="Custom period">
    {#snippet trigger(props)}<Button icon="calendar" {...props}>
        {range === "custom" && source.data
          ? `${date(source.data.from)} to ${date(customTo ?? source.data.to)}`
          : "Custom"}
      </Button>{/snippet}
    {#snippet children(close)}
      <form
        class="stack export"
        onsubmit={(event) => {
          event.preventDefault();
          if (from && to && from <= to) {
            route.setQuery({ range: "custom", from, to });
            close();
          }
        }}
      >
        <Field label="From"><Input type="date" bind:value={from} max={to} /></Field>
        <Field label="To"><Input type="date" bind:value={to} min={from} /></Field>
        <Button type="submit" variant="primary" disabled={!from || !to || from > to}>Apply</Button>
      </form>
    {/snippet}
  </Popover>
  <div class="which">
    <Select
      aria-label="Monitors"
      value={filter}
      options={[
        { value: "", label: "All monitors" },
        ...(choices.data?.groups ?? []).map((g) => ({
          value: `group:${g.id}`,
          label: g.name,
          group: "Groups",
        })),
        ...(choices.data?.monitors ?? []).map((m) => ({ value: m.id, label: m.name, group: "Monitors" })),
      ]}
      onchange={(v) => route.setQuery({ filter: v || null })}
    />
  </div>
</div>

<Loadable {source} what="the analytics">
  {#snippet skeleton()}<Skeleton height={90} /><Skeleton height={260} />{/snippet}
  {#snippet children(d)}
    {#if !d.monitors.length}
      <EmptyState
        art="no-search-results"
        title="Nothing to analyse yet"
        text="Create a monitor and come back once it has run for a while."
      >
        {#if session.can("monitors:write")}<Button variant="primary" href="/monitors/new">
            Create monitor
          </Button>{/if}
      </EmptyState>
    {:else}
      <div class={["stack", "loose", source.loading && "busy"]}>
        <dl>
          <div class="lead">
            <dt>Uptime</dt>
            <dd>{percent(d.total.uptime_pct, 3)}</dd>
            <Delta
              value={diff(d.total.uptime_pct, d.previous.uptime_pct)}
              format={(v) => `${number(v, 3)} points`}
              good="up"
            />
          </div>
          <div>
            <dt>Downtime</dt>
            <dd>{duration(d.total.downtime_ms)}</dd>
            <Delta
              value={diff(d.total.downtime_ms, d.previous.downtime_ms)}
              format={duration}
              good="down"
              words={["more", "less"]}
            />
          </div>
          <div>
            <dt>Outages</dt>
            <dd>{number(d.total.outages)}</dd>
            <Delta
              value={diff(d.total.outages, d.previous.outages)}
              format={(v) => number(v)}
              good="down"
              words={["more", "fewer"]}
            />
          </div>
          <div>
            <dt>Average response</dt>
            <dd>{latency(d.total.avg_ms)}</dd>
            <Delta value={diff(d.total.avg_ms, d.previous.avg_ms)} format={latency} good="down" />
          </div>
          <div>
            <dt>Time to recovery</dt>
            <dd>{d.mttr_ms === null ? "–" : duration(d.mttr_ms)}</dd>
            <dd class="small muted note">on average</dd>
          </div>
        </dl>

        {#if providerDowntime}
          <Callout
            title="{duration(
              providerDowntime,
            )} of the downtime overlapped with an incident at a linked provider"
          >
            The table below shows it per monitor. It is still counted as downtime.
          </Callout>
        {/if}

        <Section title="Response time">
          {const bucket = $derived(bucketOf(d.series))}
          <LineChart
            label="Response time of the selected monitors"
            series={[{ name: "Average", points: toChart(d.series) }]}
            from={d.from}
            to={d.to}
            bucketMs={bucket}
            format={latency}
            height={240}
            ranges={outageRanges(d.series, bucket).map((r) => ({
              ...r,
              tone: "down" as const,
              label: "Every check failed",
            }))}
          />
        </Section>

        <Section title="Monitors">
          <Table caption="Results per monitor" dense>
            {#snippet head()}
              <tr>
                <SortHeader label="Monitor" key="name" bind:sort />
                <SortHeader label="Uptime" key="uptime" bind:sort class="right" />
                <SortHeader label="Downtime" key="downtime" bind:sort class="right" />
                <SortHeader label="Outages" key="outages" bind:sort class="right md" />
                <SortHeader label="During provider incidents" key="provider" bind:sort class="right lg" />
                <SortHeader label="Average response" key="avg" bind:sort class="right md" />
              </tr>
            {/snippet}
            {#each rows as m (m.monitor_id)}
              <tr class="clickable">
                <td><a class="cover link-quiet" href="/monitors/{m.monitor_id}">{m.name}</a></td>
                <td class="right">{percent(m.stats.uptime_pct, 3)}</td>
                <td class="right">{m.stats.downtime_ms ? duration(m.stats.downtime_ms) : "–"}</td>
                <td class="right md">{m.stats.outages || "–"}</td>
                <td class="right lg">{m.provider_downtime_ms ? duration(m.provider_downtime_ms) : "–"}</td>
                <td class="right md">{latency(m.stats.avg_ms)}</td>
              </tr>
            {/each}
          </Table>
        </Section>

        <div class="pair">
          <Section title="Incidents per day">
            {#if d.incidents_by_day.some((i) => i.count)}
              <BarChart
                label="Incidents per day"
                items={d.incidents_by_day.map((i) => ({ label: calendarDate(i.date), value: i.count }))}
                format={(v) => plural(v, "incident")}
                height={180}
              />
            {:else}<p class="muted">No incidents in this period.</p>{/if}
          </Section>
          <Section title="Why checks failed">
            {#if d.failures_by_kind.length}
              {const top = $derived(Math.max(...d.failures_by_kind.map((f) => f.count)))}
              <ul>
                {#each [...d.failures_by_kind].sort((a, b) => b.count - a.count) as f (f.kind)}
                  <li>
                    <span>{failureNames[f.kind]}</span><span class="bar">
                      <span style:width="{(f.count / top) * 100}%"></span>
                    </span><span class="num count">{number(f.count)}</span>
                  </li>
                {/each}
              </ul>
            {:else}<p class="muted">No check failed in this period.</p>{/if}
          </Section>
        </div>

        {#if d.locations.length > 1}
          <Section title="Locations">
            <Table caption="Results per location" dense>
              {#snippet head()}<tr>
                  <th>Location</th><th class="right">Successful checks</th><th class="right md">Checks</th><th
                    class="right md"
                  >
                    Failed
                  </th><th class="right">Average response</th>
                </tr>{/snippet}
              {#each d.locations as l (l.location)}
                <tr>
                  <td>{l.name}</td><td class="right">{percent(l.stats.uptime_pct, 3)}</td><td
                    class="right md"
                  >
                    {number(l.stats.checks)}
                  </td><td class="right md">{number(l.stats.failures)}</td><td class="right">
                    {latency(l.stats.avg_ms)}
                  </td>
                </tr>
              {/each}
            </Table>
          </Section>
        {/if}
      </div>
    {/if}
  {/snippet}
</Loadable>

<style>
  .filters {
    margin-bottom: var(--sp-5);
  }
  .which {
    flex: 0 1 240px;
    min-width: 160px;
  }
  .export {
    width: 240px;
  }
  .busy {
    opacity: 0.6;
  }
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-5) var(--sp-7);
    align-items: end;
  }
  dt {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  dd:not(.note) {
    font-size: var(--fs-xl);
    font-weight: 600;
    line-height: 1.35;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.01em;
  }
  .lead dd {
    font-size: 2rem;
    line-height: 1.2;
    letter-spacing: -0.025em;
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 380px), 1fr));
    gap: var(--sp-6) var(--sp-7);
  }
  li {
    display: grid;
    grid-template-columns: minmax(120px, 1fr) minmax(80px, 1.4fr) 64px;
    align-items: center;
    gap: 12px;
    padding: 5px 0;
  }
  .bar span {
    display: block;
    height: 10px;
    min-width: 2px;
    border-radius: 0 3px 3px 0;
    background: var(--series-1);
  }
  .count {
    text-align: right;
  }
</style>
