<script lang="ts">
  import PageHeader from "../../components/PageHeader.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import Panel from "../../components/Panel.svelte";
  import PluginView from "../../components/PluginView.svelte";
  import { api } from "../../lib/api";
  import { live } from "../../lib/live";
  import {
    BUILT_IN,
    DEFAULT_LAYOUT,
    move,
    parseLayout,
    serializeLayout,
    type Span,
    type WidgetSlot,
  } from "../../lib/overview";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Organisation, Overview, PluginWidget } from "../../lib/types";
  import { Button, EmptyState, IconButton, Menu, Skeleton, toast } from "../../ui";
  import AgentsWidget from "./AgentsWidget.svelte";
  import AnnouncementsWidget from "./AnnouncementsWidget.svelte";
  import EventsWidget from "./EventsWidget.svelte";
  import IncidentsWidget from "./IncidentsWidget.svelte";
  import MonitorsWidget from "./MonitorsWidget.svelte";
  import ResponseWidget from "./ResponseWidget.svelte";
  import SummaryWidget from "./SummaryWidget.svelte";

  const base = session.base;
  const overview = new Resource((signal) => api.get<Overview>(`${base}/overview`, undefined, { signal }), {
    collections: ["monitors", "incidents", "agents", "providers", "maintenance"],
    when: (m) => m.type === "event",
    every: 60_000,
  });
  const plugins = new Resource(
    (signal) => api.get<PluginWidget[]>(`${base}/widgets`, undefined, { signal }),
    {
      collections: ["plugins"],
      every: 60_000,
    },
  );

  $effect(() =>
    live.onMessage((message) => {
      const data = overview.data;
      if (message.type !== "monitor_result" || !data) return;
      const known = data.monitors.find((m) => m.id === message.monitor_id);
      if (!known) return;
      if (known.status !== message.status) return overview.refetchSoon();
      overview.data = {
        ...data,
        monitors: data.monitors.map((m) =>
          m.id === message.monitor_id ? { ...m, latency_ms: message.latency_ms } : m,
        ),
      };
    }),
  );

  const stored = $derived(parseLayout(session.org?.settings.overview_layout));
  let draft = $state<WidgetSlot[]>();
  let saving = $state(false);
  let dragged = $state<number>();
  const slots = $derived(draft ?? stored);

  const pluginWidget = (id: string) => plugins.data?.find((w) => id === `plugin:${w.plugin_id}:${w.widget}`);
  const title = (id: string) =>
    BUILT_IN[id]?.title ?? pluginWidget(id)?.title ?? id.split(":").slice(1).join(", ");
  const links: Record<string, string> = {
    incidents: "/incidents",
    announcements: "/providers/announcements",
    monitors: "/monitors",
    response: "/analytics",
    agents: "/agents",
  };
  const available = $derived(
    [
      ...Object.entries(BUILT_IN).map(([id, w]) => ({ id, title: w.title, span: w.span })),
      ...(plugins.data ?? []).map((w) => ({
        id: `plugin:${w.plugin_id}:${w.widget}`,
        title: w.title,
        span: 4 as Span,
      })),
    ].filter((w) => !slots.some((s) => s.id === w.id)),
  );
  const sizes: { span: Span; label: string }[] = [
    { span: 4, label: "One third" },
    { span: 6, label: "Half" },
    { span: 8, label: "Two thirds" },
    { span: 12, label: "Full width" },
  ];

  async function save() {
    const org = session.org;
    if (!draft || !org) return;
    saving = true;
    try {
      const settings = { ...org.settings, overview_layout: serializeLayout(draft) };
      session.updateOrg(await api.patch<Organisation>(base, { settings }));
      draft = undefined;
      toast.success("Overview saved for everyone in the organisation.");
    } catch (error) {
      toast.error(error);
    } finally {
      saving = false;
    }
  }
</script>

<PageHeader
  title="Overview"
  description={draft ? "Drag panels, or use their buttons. Every member sees this layout." : undefined}
>
  {#snippet actions()}
    {#if draft}
      <Menu
        label="Add panel"
        items={available.length
          ? available.map((w) => ({
              label: w.title,
              onselect: () => (draft = [...slots, { id: w.id, span: w.span }]),
            }))
          : [{ label: "All panels are in use", disabled: true }]}
      >
        {#snippet trigger(props)}<Button icon="plus" {...props}>Add panel</Button>{/snippet}
      </Menu>
      <Button variant="ghost" onclick={() => (draft = [...DEFAULT_LAYOUT])}>Reset</Button>
      <Button onclick={() => (draft = undefined)}>Cancel</Button>
      <Button variant="primary" loading={saving} onclick={save}>Save layout</Button>
    {:else if session.can("org:write") && overview.data?.counts.total}
      <Button variant="ghost" icon="edit" onclick={() => (draft = [...stored])}>Customise</Button>
    {/if}
  {/snippet}
</PageHeader>

<Loadable source={overview} what="the overview">
  {#snippet skeleton()}
    <div class="stack loose"><Skeleton rows={3} height={26} /><Skeleton rows={8} height={20} gap={20} /></div>
  {/snippet}
  {#snippet children(data)}
    {#if data.counts.total === 0}
      <EmptyState
        title="Nothing is monitored yet"
        text="Add a website, API, server or scheduled job. Monitorly checks it from here and tells you when something changes."
      >
        {#if session.can("monitors:write")}
          <Button variant="primary" href="/monitors/new">Create monitor</Button>
          <Button href="/notifications">Set up notifications</Button>
        {/if}
      </EmptyState>
    {:else}
      <div class={["grid", draft && "editing"]}>
        {#each slots as slot, i (slot.id)}
          <div
            class={["cell", `span-${slot.span}`, dragged === i && "dragged"]}
            role="presentation"
            draggable={Boolean(draft)}
            ondragstart={() => (dragged = i)}
            ondragend={() => (dragged = undefined)}
            ondragover={(event) => {
              if (dragged === undefined || !draft) return;
              event.preventDefault();
              if (dragged !== i) {
                draft = move(draft, dragged, i);
                dragged = i;
              }
            }}
          >
            {#snippet tools()}
              {#if draft}
                <div class="tools">
                  <IconButton
                    icon="arrow-left"
                    label="Move {title(slot.id)} earlier"
                    size="sm"
                    disabled={i === 0}
                    onclick={() => (draft = move(slots, i, i - 1))}
                  />
                  <IconButton
                    icon="arrow-right"
                    label="Move {title(slot.id)} later"
                    size="sm"
                    disabled={i === slots.length - 1}
                    onclick={() => (draft = move(slots, i, i + 1))}
                  />
                  <Menu
                    label="Size of {title(slot.id)}"
                    items={[
                      ...sizes.map((s) => ({
                        label: s.label,
                        checked: s.span === slot.span,
                        onselect: () =>
                          (draft = slots.map((x) => (x.id === slot.id ? { ...x, span: s.span } : x))),
                      })),
                      "separator" as const,
                      {
                        label: "Remove panel",
                        icon: "trash" as const,
                        onselect: () => (draft = slots.filter((x) => x.id !== slot.id)),
                      },
                    ]}
                  />
                </div>
              {/if}
            {/snippet}
            {#if slot.id === "summary" && !draft}
              <SummaryWidget {data} />
            {:else}
              <Panel title={title(slot.id)} href={draft ? undefined : links[slot.id]} actions={tools}>
                {#if slot.id === "summary"}<SummaryWidget {data} />
                {:else if slot.id === "incidents"}<IncidentsWidget incidents={data.active_incidents} />
                {:else if slot.id === "announcements"}<AnnouncementsWidget items={data.announcements} />
                {:else if slot.id === "monitors"}<MonitorsWidget monitors={data.monitors} />
                {:else if slot.id === "events"}<EventsWidget events={data.events} />
                {:else if slot.id === "response"}<ResponseWidget points={data.response} />
                {:else if slot.id === "agents"}<AgentsWidget agents={data.agents} />
                {:else if pluginWidget(slot.id)?.error}<p class="muted">
                    The plugin could not provide this panel: {pluginWidget(slot.id)?.error}
                  </p>
                {:else if pluginWidget(slot.id)}<PluginView view={pluginWidget(slot.id)?.output} />
                {:else if plugins.loading}<Skeleton rows={3} />
                {:else}<p class="muted">
                    The plugin that provides this panel is disabled or was removed.
                  </p>{/if}
              </Panel>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  {/snippet}
</Loadable>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    gap: var(--sp-4);
  }
  .span-4 {
    grid-column: span 4;
  }
  .span-6 {
    grid-column: span 6;
  }
  .span-8 {
    grid-column: span 8;
  }
  .span-12 {
    grid-column: span 12;
  }
  .editing .cell {
    cursor: grab;
  }
  .dragged {
    opacity: 0.5;
  }
  .tools {
    display: flex;
    margin-right: -8px;
  }
  @media (max-width: 1160px) {
    .span-4 {
      grid-column: span 6;
    }
    .span-8 {
      grid-column: span 12;
    }
  }
  /* Below this the sidebar is gone and one readable column leaves no holes in the grid. */
  @media (max-width: 960px) {
    .cell {
      grid-column: 1 / -1;
    }
  }
</style>
