<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { live } from "../../lib/live";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Agent, HostMetrics } from "../../lib/types";
  import { Button, Dialog, EmptyState, Field, Input, StatusDot, Table } from "../../ui";
  import AgentInstall from "./AgentInstall.svelte";
  import Load from "./Load.svelte";

  const base = session.base;
  const list = new Resource(() => all<Agent>(`${base}/agents`), {
    collections: ["agents"],
    when: (m) => m.type === "event" && m.event.kind.startsWith("agent."),
  });
  const canWrite = $derived(session.can("agents:write"));
  $effect(() =>
    live.onMessage((m) => {
      if (m.type === "agent_metrics")
        list.data = list.data?.map((a) =>
          a.id === m.agent_id
            ? { ...a, online: true, last_metrics: m.metrics, last_seen_at: m.metrics.at }
            : a,
        );
    }),
  );

  let open = $state(false);
  let created = $state<{ agent: Agent; token: string }>();
  let name = $state("");
  let place = $state("");
  const form = new Form();
  function start() {
    created = undefined;
    name = place = "";
    form.errors = {};
    open = true;
  }
  async function create() {
    await form.submit(
      async () => {
        created = await api.post<{ agent: Agent; token: string }>(`${base}/agents`, {
          name: name.trim(),
          location: place.trim(),
        });
        void list.refetch();
      },
      { name: required(name, "Enter a name.") },
    );
  }
  const connected = $derived(list.data?.find((a) => a.id === created?.agent.id)?.online);
  const memory = (m: HostMetrics) => (m.memory_total ? (m.memory_used / m.memory_total) * 100 : 0);
  const fullest = (m: HostMetrics) =>
    Math.max(0, ...m.disks.map((d) => (d.total ? (d.used / d.total) * 100 : 0)));
</script>

<PageHeader
  title="Agents"
  description="Agents run checks from other machines and networks, and report how those machines are doing."
>
  {#snippet actions()}
    {#if canWrite}<Button variant="primary" icon="plus" onclick={start}>Add agent</Button>{/if}
  {/snippet}
</PageHeader>

<Loadable source={list} what="agents">
  {#snippet children(agents)}
    {#if agents.length}
      <Table caption="Agents">
        {#snippet head()}
          <tr>
            <th>Name</th><th>Status</th><th class="md">Processor</th><th class="md">Memory</th><th class="lg">
              Fullest disk
            </th><th class="lg">Version</th><th class="right">Last seen</th>
          </tr>
        {/snippet}
        {#each [...agents].sort((a, b) => Number(a.online) - Number(b.online) || a.name.localeCompare(b.name)) as a (a.id)}
          <tr class="clickable">
            <td>
              <a class="cover name" href="/agents/{a.id}">{a.name}</a>
              <div class="muted small">{[a.location, a.hostname].filter(Boolean).join(", ")}</div>
            </td>
            <td>
              {#if !a.enabled}<StatusDot status="paused" label="Disabled" />
              {:else if a.online}<StatusDot status="up" label="Online" />
              {:else if a.last_seen_at}<StatusDot status="down" label="Offline" />
              {:else}<StatusDot status="pending" label="Not connected yet" />{/if}
            </td>
            <td class="md">
              {#if a.last_metrics && a.online}<Load value={a.last_metrics.cpu_pct} />{:else}–{/if}
            </td>
            <td class="md">
              {#if a.last_metrics && a.online}<Load value={memory(a.last_metrics)} />{:else}–{/if}
            </td>
            <td class="lg">
              {#if a.last_metrics && a.online}<Load value={fullest(a.last_metrics)} />{:else}–{/if}
            </td>
            <td class="lg muted">{a.version || "–"}</td>
            <td class="right min"><TimeAgo at={a.last_seen_at} /></td>
          </tr>
        {/each}
      </Table>
    {:else}
      <EmptyState
        art="no-agents"
        title="No agents yet"
        text="Install an agent to check services inside a private network, to compare several locations, or to watch the load of a server."
      >
        {#if canWrite}<Button variant="primary" onclick={start}>Add agent</Button>{/if}
      </EmptyState>
    {/if}
  {/snippet}
</Loadable>

<Dialog
  bind:open
  size={created ? "lg" : "sm"}
  title={created ? `Install ${created.agent.name}` : "Add agent"}
  persistent={Boolean(created) && !connected}
  onsubmit={created ? undefined : create}
>
  {#if created}
    <AgentInstall token={created.token} />
    <p class="wait">
      <StatusDot
        status={connected ? "up" : "pending"}
        label={connected ? "The agent is connected." : "Waiting for the agent to connect."}
      />
    </p>
  {:else}
    <div class="stack">
      <Field label="Name" error={form.errors.name}>
        <Input bind:value={name} placeholder="fra-edge-1" autofocus />
      </Field>
      <Field label="Location" help="Shown next to check results." optional error={form.errors.location}>
        <Input bind:value={place} placeholder="Frankfurt" />
      </Field>
    </div>
  {/if}
  {#snippet footer()}
    {#if created}
      <Button variant="primary" onclick={() => (open = false)}>
        {connected ? "Done" : "I have stored the token"}
      </Button>
    {:else}
      <Button onclick={() => (open = false)}>Cancel</Button>
      <Button type="submit" variant="primary" loading={form.busy}>Add agent</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .name {
    color: var(--text);
    font-weight: 550;
  }
  .wait {
    padding-top: var(--sp-4);
  }
</style>
