<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import { all, api } from "../../lib/api";
  import { clock } from "../../lib/clock.svelte";
  import { Form, required } from "../../lib/form.svelte";
  import { dateTime, duration } from "../../lib/format";
  import { incidentStatusNames, severityNames } from "../../lib/incidents";
  import { go } from "../../lib/location.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Incident, IncidentSeverity, IncidentStatus, Monitor, StatusPage } from "../../lib/types";
  import {
    Badge,
    Button,
    Checkbox,
    confirm,
    Dialog,
    Field,
    Input,
    Menu,
    Segmented,
    StatusDot,
    Textarea,
    toast,
  } from "../../ui";
  import Affected from "./Affected.svelte";
  import SeverityBadge from "./SeverityBadge.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const base = $derived(`${session.base}/incidents/${id}`);
  const canWrite = $derived(session.can("incidents:write"));
  const incident = new Resource((signal) => api.get<Incident>(base, undefined, { signal }), {
    collections: ["incidents"],
  });
  const monitors = new Resource(() => all<Monitor>(`${session.base}/monitors`), {
    collections: ["monitors"],
    when: (m) => m.type === "event",
  });
  const pages = new Resource(() => all<StatusPage>(`${session.base}/status-pages`));

  const update = $state({
    status: undefined as IncidentStatus | undefined,
    message: "",
    public: true,
    notify_subscribers: true,
  });
  const form = new Form();
  async function post(i: Incident) {
    const status = update.status ?? i.status;
    const done = await form.submit(
      async () =>
        (incident.data = await api.post<Incident>(`${base}/updates`, {
          status,
          message: update.message.trim(),
          public: update.public,
          notify_subscribers: update.public && update.notify_subscribers && i.status_page_ids.length > 0,
        })),
      { message: required(update.message, "Write a short update.") },
    );
    if (done) {
      update.message = "";
      update.status = undefined;
      toast.success(status === "resolved" ? "Incident resolved." : "Update posted.");
    }
  }
  async function acknowledge() {
    try {
      incident.data = await api.post<Incident>(`${base}/acknowledge`);
      toast.success("Acknowledged. Escalation and reminders stop.");
    } catch (error) {
      toast.error(error);
    }
  }
  async function remove(i: Incident) {
    const ok = await confirm({
      title: `Delete “${i.title}”?`,
      message: "The incident and its timeline disappear from status pages too. This cannot be undone.",
      confirmLabel: "Delete incident",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.delete(base);
      await go("/incidents");
    } catch (error) {
      toast.error(error);
    }
  }

  let editing = $state(false);
  let draft = $state({
    title: "",
    severity: "major" as IncidentSeverity,
    cause: "",
    monitor_ids: [] as string[],
    status_page_ids: [] as string[],
  });
  const editor = new Form();
  function edit(i: Incident) {
    draft = {
      title: i.title,
      severity: i.severity,
      cause: i.cause,
      monitor_ids: [...i.monitor_ids],
      status_page_ids: [...i.status_page_ids],
    };
    editing = true;
  }
  async function save() {
    if (
      await editor.submit(
        async () => (incident.data = await api.patch<Incident>(base, $state.snapshot(draft))),
        { title: required(draft.title, "Enter a title.") },
      )
    )
      editing = false;
  }
  const origins = {
    manual: "Reported by hand",
    automatic: "Opened automatically",
    automation: "Opened by an automation",
  };
</script>

<Loadable source={incident} what="the incident">
  {#snippet children(i)}
    <PageHeader title={i.title} parent={{ label: "Incidents", href: "/incidents" }}>
      {#snippet meta()}<SeverityBadge severity={i.severity} />{/snippet}
      {#snippet actions()}
        {#if canWrite}
          {#if !i.resolved_at && !i.acknowledged_at}<Button
              variant="primary"
              icon="check"
              onclick={acknowledge}
            >
              Acknowledge
            </Button>{/if}
          <Button icon="edit" onclick={() => edit(i)}>Edit</Button>
          <Menu
            label="More actions"
            items={[{ label: "Delete", icon: "trash", danger: true, onselect: () => void remove(i) }]}
          />
        {/if}
      {/snippet}
    </PageHeader>

    <div class="layout">
      <div class="stack loose">
        <p class="state">
          <StatusDot
            status={i.resolved_at ? "up" : i.severity === "minor" ? "degraded" : "down"}
            size={14}
            label={incidentStatusNames[i.status]}
          />
          <span class="muted">
            {i.resolved_at
              ? `after ${duration(i.resolved_at - i.started_at)}`
              : `for ${duration(clock.now - i.started_at)}`}
          </span>
        </p>

        {#if canWrite}
          <form class="stack compose" novalidate onsubmit={(event) => (event.preventDefault(), void post(i))}>
            <Field
              label={i.resolved_at ? "Add a note or reopen" : "Post an update"}
              error={form.errors.message}
            >
              <Textarea
                bind:value={update.message}
                rows={3}
                placeholder="What has changed since the last update?"
              />
            </Field>
            <Segmented
              label="State"
              size="sm"
              value={update.status ?? i.status}
              onchange={(v) => (update.status = v)}
              options={(["investigating", "identified", "monitoring", "resolved"] as const).map((s) => ({
                value: s,
                label: incidentStatusNames[s],
              }))}
            />
            <div class="row wrap">
              {#if i.status_page_ids.length}
                <Checkbox bind:checked={update.public}>Show on status pages</Checkbox>
                {#if update.public}<Checkbox bind:checked={update.notify_subscribers}>
                    Email subscribers
                  </Checkbox>{/if}
              {/if}
              <span class="grow"></span>
              <Button type="submit" variant="primary" loading={form.busy}>
                {(update.status ?? i.status) === "resolved" && !i.resolved_at
                  ? "Resolve incident"
                  : "Post update"}
              </Button>
            </div>
          </form>
        {/if}

        <Section title="Timeline">
          <ol>
            {#each [...i.updates].sort((a, b) => b.at - a.at) as u (u.id)}
              <li>
                <div class="when num">{dateTime(u.at)}</div>
                <div class="entry">
                  <p>
                    <strong>{incidentStatusNames[u.status]}</strong>
                    <span class="muted">{u.author}</span>{#if !u.public}&nbsp;<Badge>Internal</Badge>{/if}
                  </p>
                  <p class="message">{u.message}</p>
                </div>
              </li>
            {/each}
            {#if i.acknowledged_at}
              <li>
                <div class="when num">{dateTime(i.acknowledged_at)}</div>
                <div class="entry">
                  <p><strong>Acknowledged</strong> <span class="muted">{i.acknowledged_by}</span></p>
                </div>
              </li>
            {/if}
            <li>
              <div class="when num">{dateTime(i.started_at)}</div>
              <div class="entry">
                <p><strong>Started</strong> <span class="muted">{origins[i.origin]}</span></p>
              </div>
            </li>
          </ol>
        </Section>
      </div>

      <aside class="stack loose">
        {#if i.cause}<div>
            <h2>Cause</h2>
            <p class="message">{i.cause}</p>
          </div>{/if}
        <div>
          <h2>Affected monitors</h2>
          <ul>
            {#each i.monitor_ids as mid (mid)}
              {const m = $derived(monitors.data?.find((x) => x.id === mid))}
              <li>
                {#if m}<a class="link-quiet" href="/monitors/{mid}">
                    <StatusDot status={m.status} label={m.name} />
                  </a>{:else if monitors.data}<span class="muted">Deleted monitor</span>{/if}
              </li>
            {:else}<li class="muted">None selected</li>{/each}
          </ul>
        </div>
        <div>
          <h2>Status pages</h2>
          <ul>
            {#each i.status_page_ids as pid (pid)}
              {const p = $derived(pages.data?.find((x) => x.id === pid))}
              <li>
                {#if p}<a href="/status-pages/{pid}">{p.name}</a>{:else if pages.data}<span class="muted">
                    Deleted page
                  </span>{/if}
              </li>
            {:else}<li class="muted">Not shown publicly</li>{/each}
          </ul>
        </div>
      </aside>
    </div>
  {/snippet}
</Loadable>

<Dialog bind:open={editing} title="Edit incident" onsubmit={save}>
  <div class="stack">
    <Field label="Title" error={editor.errors.title}><Input bind:value={draft.title} /></Field>
    <Field label="Severity" group>
      <Segmented
        label="Severity"
        bind:value={draft.severity}
        options={(["minor", "major", "critical"] as const).map((s) => ({
          value: s,
          label: severityNames[s],
        }))}
      />
    </Field>
    <Field
      label="Cause"
      optional
      help="For your own records. It is not shown on status pages."
      error={editor.errors.cause}
    >
      <Textarea bind:value={draft.cause} rows={3} />
    </Field>
    {#if editing}<Affected
        bind:monitors={draft.monitor_ids}
        bind:pages={draft.status_page_ids}
        errors={editor.errors}
      />{/if}
  </div>
  {#snippet footer()}
    <Button onclick={() => (editing = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={editor.busy}>Save</Button>
  {/snippet}
</Dialog>

<style>
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 260px;
    gap: var(--sp-7);
  }
  .state {
    display: flex;
    flex-wrap: wrap;
    gap: 0 8px;
    align-items: baseline;
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .state .muted {
    font-weight: 400;
  }
  .compose {
    padding: var(--sp-4);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    gap: var(--sp-3);
  }
  .compose .row {
    gap: var(--sp-3) var(--sp-4);
  }
  ol li {
    display: grid;
    grid-template-columns: 150px minmax(0, 1fr);
    gap: var(--sp-4);
    padding: var(--sp-3) 0;
    border-bottom: 1px solid var(--border);
  }
  .when {
    color: var(--text-2);
    font-size: var(--fs-sm);
    line-height: 1.6;
  }
  .message {
    max-width: 72ch;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  h2 {
    margin-bottom: 6px;
    font-size: var(--fs-md);
  }
  aside li {
    padding: 4px 0;
    overflow-wrap: anywhere;
  }
  @media (max-width: 960px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
      gap: var(--sp-6);
    }
  }
  @media (max-width: 560px) {
    ol li {
      grid-template-columns: minmax(0, 1fr);
      gap: 0;
    }
  }
</style>
