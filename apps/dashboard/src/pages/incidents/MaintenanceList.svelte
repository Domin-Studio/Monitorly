<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { dateTime, duration, fromLocalInput, plural, timezone, toLocalInput } from "../../lib/format";
  import { maintenanceStatusNames } from "../../lib/incidents";
  import { PagedList } from "../../lib/list.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Maintenance, MaintenanceStatus } from "../../lib/types";
  import {
    Button,
    Checkbox,
    confirm,
    Dialog,
    EmptyState,
    Field,
    Input,
    Menu,
    Select,
    StatusDot,
    Tabs,
    Textarea,
    toast,
    type MenuItem,
  } from "../../ui";
  import Affected from "./Affected.svelte";
  import { incidentTabs } from "./tabs";

  const base = session.base;
  const list = new PagedList<Maintenance>(() => ({ path: `${base}/maintenance` }), {
    collections: ["maintenance"],
  });
  const canWrite = $derived(session.can("incidents:write"));
  const repeats = {
    none: "Does not repeat",
    daily: "Every day",
    weekly: "Every week",
    monthly: "Every month",
  };

  let editing = $state<string | "new">();
  let draft = $state(blank());
  let start = $state("");
  let end = $state("");
  const form = new Form();
  function blank() {
    return {
      title: "",
      description: "",
      recurrence: "none" as Maintenance["recurrence"],
      timezone: timezone(),
      monitor_ids: [] as string[],
      status_page_ids: [] as string[],
      notify_subscribers: true,
    };
  }
  function edit(m?: Maintenance) {
    const next = Math.ceil(Date.now() / 3_600_000) * 3_600_000 + 86_400_000;
    draft = m
      ? {
          title: m.title,
          description: m.description,
          recurrence: m.recurrence,
          timezone: m.timezone,
          monitor_ids: [...m.monitor_ids],
          status_page_ids: [...m.status_page_ids],
          notify_subscribers: m.notify_subscribers,
        }
      : blank();
    start = toLocalInput(m?.starts_at ?? next);
    end = toLocalInput(m?.ends_at ?? next + 3_600_000);
    form.errors = {};
    editing = m?.id ?? "new";
  }
  const from = $derived(fromLocalInput(start));
  const to = $derived(fromLocalInput(end));
  async function save() {
    const body = { ...$state.snapshot(draft), starts_at: from, ends_at: to };
    const done = await form.submit(
      () =>
        editing === "new"
          ? api.post(`${base}/maintenance`, body)
          : api.patch(`${base}/maintenance/${editing}`, body),
      {
        title: required(draft.title, "Enter a title."),
        starts_at: from === null && "Enter a date and time.",
        ends_at:
          to === null
            ? "Enter a date and time."
            : from !== null && to <= from && "The end must be after the start.",
      },
    );
    if (done) {
      editing = undefined;
      void list.refetch();
    }
  }
  async function setStatus(m: Maintenance, status: MaintenanceStatus, message: string) {
    try {
      await api.patch(`${base}/maintenance/${m.id}`, { status });
      toast.success(message);
    } catch (error) {
      toast.error(error);
    }
    void list.refetch();
  }
  async function remove(m: Maintenance) {
    if (
      !(await confirm({
        title: `Delete “${m.title}”?`,
        message: "It also disappears from status pages.",
        confirmLabel: "Delete maintenance",
        danger: true,
      }))
    )
      return;
    await api.delete(`${base}/maintenance/${m.id}`).catch(toast.error);
    void list.refetch();
  }
  const actions = (m: Maintenance): MenuItem[] => [
    ...(m.status === "scheduled" || m.status === "in_progress"
      ? [{ label: "Edit", icon: "edit" as const, onselect: () => edit(m) }]
      : []),
    ...(m.status === "scheduled"
      ? [
          {
            label: "Start now",
            icon: "play" as const,
            onselect: () => void setStatus(m, "in_progress", "Maintenance started."),
          },
          {
            label: "Cancel maintenance",
            icon: "close" as const,
            onselect: () => void setStatus(m, "cancelled", "Maintenance cancelled."),
          },
        ]
      : []),
    ...(m.status === "in_progress"
      ? [
          {
            label: "End now",
            icon: "check" as const,
            onselect: () => void setStatus(m, "completed", "Maintenance ended. Alerts are active again."),
          },
        ]
      : []),
    { label: "Delete", icon: "trash", danger: true, onselect: () => void remove(m) },
  ];
  const mark = {
    scheduled: "pending",
    in_progress: "maintenance",
    completed: "up",
    cancelled: "paused",
  } as const;
</script>

<PageHeader title="Incidents">
  {#snippet actions()}
    {#if canWrite}<Button variant="primary" icon="plus" onclick={() => edit()}>Plan maintenance</Button>{/if}
  {/snippet}
</PageHeader>
<div class="stack">
  <Tabs label="Incidents" items={incidentTabs} value="maintenance" />
  {#if list.loaded && !list.items.length}
    <EmptyState
      title="No maintenance planned"
      text="Monitors in a maintenance window send no alerts, and the time does not count against their uptime. Status pages can announce it in advance."
    >
      {#if canWrite}<Button variant="primary" onclick={() => edit()}>Plan maintenance</Button>{/if}
    </EmptyState>
  {:else}
    <PagedTable
      {list}
      caption="Maintenance windows"
      what="maintenance windows"
      dense={false}
      emptyTitle="No maintenance planned"
    >
      {#snippet head()}<tr>
          <th>Maintenance</th><th>State</th><th class="wide">Start</th><th class="md">Length</th><th
            class="lg"
          >
            Repeats
          </th><th class="lg">Monitors</th><th></th>
        </tr>{/snippet}
      {#snippet row(m)}
        <tr>
          <td>
            <span class="title">{m.title}</span>{#if m.description}<div class="small muted">
                {m.description}
              </div>{/if}
            <div class="small muted narrow">{dateTime(m.starts_at)}</div>
          </td>
          <td><StatusDot status={mark[m.status]} label={maintenanceStatusNames[m.status]} /></td>
          <td class="wide">{dateTime(m.starts_at)}</td>
          <td class="md">{duration(m.ends_at - m.starts_at)}</td>
          <td class="lg muted">{m.recurrence === "none" ? "–" : repeats[m.recurrence]}</td>
          <td class="lg">{m.monitor_ids.length ? plural(m.monitor_ids.length, "monitor") : "–"}</td>
          <td class="actions">
            {#if canWrite}<Menu label="Actions for {m.title}" items={actions(m)} />{/if}
          </td>
        </tr>
      {/snippet}
    </PagedTable>
  {/if}
</div>

<Dialog
  open={editing !== undefined}
  title={editing === "new" ? "Plan maintenance" : "Edit maintenance"}
  onsubmit={save}
  onclose={() => (editing = undefined)}
>
  {#if editing}
    <div class="stack">
      <Field label="Title" error={form.errors.title}>
        <Input bind:value={draft.title} placeholder="Database upgrade" autofocus />
      </Field>
      <Field label="Description" optional error={form.errors.description}>
        <Textarea bind:value={draft.description} rows={2} />
      </Field>
      <div class="form-grid">
        <Field label="Start" error={form.errors.starts_at} help={timezone().replaceAll("_", " ")}>
          <Input type="datetime-local" bind:value={start} />
        </Field>
        <Field
          label="End"
          error={form.errors.ends_at}
          help={from !== null && to !== null && to > from ? duration(to - from) : undefined}
        >
          <Input type="datetime-local" bind:value={end} />
        </Field>
      </div>
      <Field label="Repeat">
        <Select
          bind:value={draft.recurrence}
          options={(["none", "daily", "weekly", "monthly"] as const).map((r) => ({
            value: r,
            label: repeats[r],
          }))}
        />
      </Field>
      {#if draft.recurrence !== "none"}
        <Field
          label="Time zone"
          error={form.errors.timezone}
          help="Repetitions keep the local time here when the clocks change."
        >
          <TimezoneSelect bind:value={draft.timezone} />
        </Field>
      {/if}
      <Affected bind:monitors={draft.monitor_ids} bind:pages={draft.status_page_ids} errors={form.errors} />
      {#if draft.status_page_ids.length}<Checkbox bind:checked={draft.notify_subscribers}>
          Email the subscribers of these pages
        </Checkbox>{/if}
    </div>
  {/if}
  {#snippet footer()}
    <Button onclick={() => (editing = undefined)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>
      {editing === "new" ? "Plan maintenance" : "Save"}
    </Button>
  {/snippet}
</Dialog>

<style>
  .title {
    font-weight: 550;
  }
</style>
