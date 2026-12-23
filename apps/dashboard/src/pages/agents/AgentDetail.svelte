<script lang="ts">
  import LineChart from "../../charts/LineChart.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { bytes, duration, number, percent, plural, rate } from "../../lib/format";
  import { go } from "../../lib/location.svelte";
  import { kindName, target } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Agent, HostMetrics, Monitor } from "../../lib/types";
  import {
    Badge,
    Button,
    Callout,
    confirm,
    Dialog,
    EmptyState,
    Field,
    Input,
    Menu,
    Segmented,
    Skeleton,
    StatusDot,
    Table,
    toast,
  } from "../../ui";
  import AgentInstall from "./AgentInstall.svelte";
  import Load from "./Load.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const base = $derived(`${session.base}/agents`);
  const canWrite = $derived(session.can("agents:write"));
  const mine = (m: { type: string }) =>
    m.type === "agent_metrics" && (m as { agent_id?: string }).agent_id === id;
  // The API has no route for a single agent; the list is short.
  const agent = new Resource(
    async () => {
      const found = (await all<Agent>(base)).find((a) => a.id === id);
      if (!found) throw new Error("This agent does not exist or was deleted.");
      return found;
    },
    { collections: ["agents"], when: mine },
  );
  const monitors = new Resource(
    async () =>
      (await all<Monitor>(`${session.base}/monitors`)).filter((m) => m.settings.locations.includes(id)),
    { collections: ["monitors"] },
  );

  const spans = { "1h": 3_600_000, "24h": 86_400_000, "7d": 604_800_000 };
  let span = $state<keyof typeof spans>("24h");
  const metrics = new Resource(
    async (signal) => {
      const to = Date.now();
      const from = to - spans[span];
      return {
        from,
        to,
        points: await api.get<HostMetrics[]>(`${base}/${id}/metrics`, { from, to }, { signal }),
      };
    },
    { every: 60_000 },
  );
  const bucket = $derived.by(() => {
    const points = metrics.data?.points ?? [];
    return points.length > 1 ? (points[points.length - 1].at - points[0].at) / (points.length - 1) : 60_000;
  });
  const pick = (get: (m: HostMetrics) => number) =>
    (metrics.data?.points ?? []).map((m) => ({ at: m.at, value: get(m) }));
  const share = (used: number, total: number) => (total ? (used / total) * 100 : 0);

  let editing = $state(false);
  let name = $state("");
  let place = $state("");
  let token = $state<string>();
  const form = new Form();
  async function save() {
    const done = await form.submit(
      () => api.patch(`${base}/${id}`, { name: name.trim(), location: place.trim() }),
      { name: required(name, "Enter a name.") },
    );
    if (done) {
      editing = false;
      void agent.refetch();
    }
  }
  async function toggle(a: Agent) {
    try {
      await api.patch(`${base}/${id}`, { enabled: !a.enabled });
      toast.success(a.enabled ? "Disabled. The agent can no longer connect." : "Enabled.");
      void agent.refetch();
    } catch (error) {
      toast.error(error);
    }
  }
  async function rotate(a: Agent) {
    const ok = await confirm({
      title: `Create a new token for ${a.name}?`,
      message:
        "The current token stops working at once. The agent stays offline until you enter the new token on its machine.",
      confirmLabel: "Create new token",
      danger: true,
    });
    if (!ok) return;
    try {
      token = (await api.post<{ token: string }>(`${base}/${id}/token`)).token;
    } catch (error) {
      toast.error(error);
    }
  }
  async function remove(a: Agent) {
    const used = monitors.data?.length ?? 0;
    const ok = await confirm({
      title: `Delete ${a.name}?`,
      message: used
        ? `${plural(used, "monitor")} use this agent and lose it as a location. This cannot be undone.`
        : "Its metrics are deleted too. This cannot be undone.",
      confirmLabel: "Delete agent",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.delete(`${base}/${id}`);
      await go("/agents");
    } catch (error) {
      toast.error(error);
    }
  }
</script>

<Loadable source={agent} what="the agent">
  {#snippet children(a)}
    <PageHeader title={a.name} parent={{ label: "Agents", href: "/agents" }}>
      {#snippet meta()}
        {#if !a.enabled}<StatusDot status="paused" label="Disabled" />{:else if a.online}<StatusDot
            status="up"
            label="Online"
          />{:else if a.last_seen_at}<StatusDot status="down" label="Offline" />{:else}<StatusDot
            status="pending"
            label="Not connected yet"
          />{/if}
      {/snippet}
      {#snippet actions()}
        {#if canWrite}
          <Button icon="edit" onclick={() => ((name = a.name), (place = a.location), (editing = true))}>
            Edit
          </Button>
          <Menu
            label="More actions"
            items={[
              { label: "Create new token", icon: "key", onselect: () => void rotate(a) },
              {
                label: a.enabled ? "Disable" : "Enable",
                icon: a.enabled ? "pause" : "play",
                onselect: () => void toggle(a),
              },
              "separator",
              { label: "Delete", icon: "trash", danger: true, onselect: () => void remove(a) },
            ]}
          />
        {/if}
      {/snippet}
    </PageHeader>
    <div class="stack loose">
      {#if a.enabled && !a.online && a.last_seen_at}
        <Callout tone="danger" title="This agent is offline">
          Its checks are paused. Look at the agent's log on {a.hostname || "the machine"}, and check that it
          can reach {location.host}.
        </Callout>
      {:else if !a.last_seen_at}
        <Callout title="Not connected yet">
          Install the agent on the machine. If you no longer have the token, create a new one from the menu
          above.
        </Callout>
      {/if}

      <dl>
        <div>
          <dt>Location</dt>
          <dd>{a.location || "–"}</dd>
        </div>
        <div>
          <dt>Host</dt>
          <dd>{a.hostname || "–"}</dd>
        </div>
        <div>
          <dt>System</dt>
          <dd>{[a.os, a.arch].filter(Boolean).join(", ") || "–"}</dd>
        </div>
        <div>
          <dt>Version</dt>
          <dd>{a.version || "–"}</dd>
        </div>
        <div>
          <dt>Address</dt>
          <dd class="num">{a.last_ip || "–"}</dd>
        </div>
        <div>
          <dt>Last seen</dt>
          <dd><TimeAgo at={a.last_seen_at} /></dd>
        </div>
        {#if a.last_metrics}<div>
            <dt>Running for</dt>
            <dd>{duration(a.last_metrics.uptime_secs * 1000)}</dd>
          </div>{/if}
      </dl>

      {#if a.last_metrics}
        <Section title="Load">
          {#snippet actions()}
            <Segmented
              size="sm"
              label="Period"
              bind:value={span}
              options={[
                { value: "1h", label: "1 h" },
                { value: "24h", label: "24 h" },
                { value: "7d", label: "7 d" },
              ]}
            />
          {/snippet}
          {#if metrics.data}
            {const shared = $derived({
              from: metrics.data.from,
              to: metrics.data.to,
              bucketMs: bucket,
              height: 170,
              busy: metrics.loading,
            })}
            <div class="charts">
              <div>
                <h3>Processor</h3>
                <LineChart
                  label="Processor use"
                  series={[{ name: "Processor", points: pick((m) => m.cpu_pct) }]}
                  format={(v) => percent(v, 0)}
                  max={100}
                  {...shared}
                />
              </div>
              <div>
                <h3>Memory <span class="muted">of {bytes(a.last_metrics.memory_total)}</span></h3>
                <LineChart
                  label="Memory use"
                  series={[{ name: "Memory", points: pick((m) => share(m.memory_used, m.memory_total)) }]}
                  format={(v) => percent(v, 0)}
                  max={100}
                  {...shared}
                />
              </div>
              <div>
                <h3>Network</h3>
                <LineChart
                  label="Network traffic"
                  series={[
                    { name: "Received", points: pick((m) => m.net_rx_bps) },
                    { name: "Sent", points: pick((m) => m.net_tx_bps) },
                  ]}
                  format={rate}
                  {...shared}
                />
              </div>
              <div>
                <h3>Load average <span class="muted">1 minute</span></h3>
                <LineChart
                  label="Load average"
                  series={[{ name: "Load", points: pick((m) => m.load1) }]}
                  format={(v) => number(v, 1)}
                  {...shared}
                />
              </div>
            </div>
          {:else}<Skeleton height={360} />{/if}
        </Section>
        <Section title="Disks">
          <Table caption="Disks" dense>
            {#snippet head()}<tr>
                <th>Mount</th><th>Used</th><th class="right">Free</th><th class="right md">Size</th>
              </tr>{/snippet}
            {#each a.last_metrics.disks as d (d.mount)}
              <tr>
                <td><code>{d.mount}</code></td><td><Load value={share(d.used, d.total)} /></td><td
                  class="right"
                >
                  {bytes(d.total - d.used)}
                </td><td class="right md">{bytes(d.total)}</td>
              </tr>
            {/each}
          </Table>
        </Section>
      {/if}

      <Section title="Monitors at this location">
        <Loadable source={monitors} what="monitors" rows={3}>
          {#snippet children(items)}
            {#if items.length}
              <Table caption="Monitors that use this agent" dense>
                {#snippet head()}<tr>
                    <th>Status</th><th>Name</th><th class="md">Type</th><th class="md">Target</th>
                  </tr>{/snippet}
                {#each items as m (m.id)}
                  <tr class="clickable">
                    <td class="min"><StatusDot status={m.status} label /></td><td>
                      <a class="cover" href="/monitors/{m.id}">{m.name}</a>
                    </td><td class="md">{kindName(m.spec.type)}</td><td class="md muted">{target(m.spec)}</td>
                  </tr>
                {/each}
              </Table>
            {:else}<EmptyState
                compact
                title="No monitor uses this agent"
                text="Select it under Locations when you create or edit a monitor."
              />{/if}
          {/snippet}
        </Loadable>
      </Section>

      <Section title="Permitted checks" description="Set in the configuration file on the machine.">
        <div class="stack tight">
          <div class="row wrap">
            {#each a.allowed_kinds as kind (kind)}<Badge>{kindName(kind)}</Badge>{:else}<span class="muted">
                Known after the agent has connected.
              </span>{/each}
          </div>
          {#if a.scripts.length}<p>
              Scripts: {#each a.scripts as script, i (script)}{i ? ", " : ""}<code>{script}</code>{/each}
            </p>{/if}
        </div>
      </Section>
    </div>
  {/snippet}
</Loadable>

<Dialog bind:open={editing} title="Edit agent" size="sm" onsubmit={save}>
  <div class="stack">
    <Field label="Name" error={form.errors.name}><Input bind:value={name} /></Field>
    <Field label="Location" optional error={form.errors.location}><Input bind:value={place} /></Field>
  </div>
  {#snippet footer()}
    <Button onclick={() => (editing = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>Save</Button>
  {/snippet}
</Dialog>
<Dialog
  open={token !== undefined}
  title="New agent token"
  size="lg"
  persistent
  onclose={() => (token = undefined)}
>
  {#if token}<AgentInstall {token} />{/if}
  {#snippet footer()}<Button variant="primary" onclick={() => (token = undefined)}>
      I have stored the token
    </Button>{/snippet}
</Dialog>

<style>
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-3) var(--sp-6);
  }
  dt {
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  dd {
    font-weight: 550;
  }
  .charts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 420px), 1fr));
    gap: var(--sp-6);
  }
  h3 {
    margin-bottom: 6px;
  }
  h3 span {
    font-weight: 400;
  }
</style>
