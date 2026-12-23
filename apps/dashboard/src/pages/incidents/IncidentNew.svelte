<script lang="ts">
  import PageHeader from "../../components/PageHeader.svelte";
  import { api } from "../../lib/api";
  import { unsavedGuard } from "../../lib/dirty.svelte";
  import { Form, required } from "../../lib/form.svelte";
  import { fromLocalInput, timezone, toLocalInput } from "../../lib/format";
  import { incidentStatusNames, severityNames } from "../../lib/incidents";
  import { go, route } from "../../lib/location.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Incident, IncidentSeverity, IncidentStatus } from "../../lib/types";
  import { Button, Callout, Checkbox, Field, Input, Segmented, Select, Textarea } from "../../ui";
  import Affected from "./Affected.svelte";

  const preset = route.query.get("monitor");
  const draft = $state({
    title: "",
    status: "investigating" as IncidentStatus,
    severity: "major" as IncidentSeverity,
    message: "",
    monitor_ids: preset ? [preset] : [],
    status_page_ids: [] as string[],
    notify_subscribers: true,
  });
  let started = $state(toLocalInput(Date.now()));
  const form = new Form();
  const guard = unsavedGuard(() => [draft, started]);
  const allowed = $derived(session.can("incidents:write"));

  async function save() {
    const at = fromLocalInput(started);
    await form.submit(
      async () => {
        const incident = await api.post<Incident>(`${session.base}/incidents`, {
          ...$state.snapshot(draft),
          notify_subscribers: draft.notify_subscribers && draft.status_page_ids.length > 0,
          started_at: at,
        });
        guard.release();
        await go(`/incidents/${incident.id}`);
      },
      {
        title: required(draft.title, "Enter a title."),
        message: required(draft.message, "Describe what is happening."),
        started_at:
          at === null
            ? "Enter a date and time."
            : at > Date.now() + 60_000 &&
              "The start cannot be in the future. Plan a maintenance window instead.",
      },
    );
  }
</script>

<PageHeader title="Report incident" parent={{ label: "Incidents", href: "/incidents" }} />
{#if !allowed}
  <Callout tone="warning" title="You cannot report incidents">
    Your role is read-only. Ask an administrator of the organisation for the editor role.
  </Callout>
{:else}
  <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
    <Field label="Title" error={form.errors.title}>
      <Input bind:value={draft.title} placeholder="Payments are delayed" autofocus />
    </Field>
    <Field
      label="What is happening"
      error={form.errors.message}
      help={draft.status_page_ids.length ? "Visitors of the selected status pages can read this." : undefined}
    >
      <Textarea bind:value={draft.message} rows={4} />
    </Field>
    <div class="form-grid">
      <Field label="Severity" group>
        <Segmented
          full
          label="Severity"
          bind:value={draft.severity}
          options={(["minor", "major", "critical"] as const).map((s) => ({
            value: s,
            label: severityNames[s],
          }))}
        />
      </Field>
      <Field label="State">
        <Select
          bind:value={draft.status}
          options={(["investigating", "identified", "monitoring"] as const).map((s) => ({
            value: s,
            label: incidentStatusNames[s],
          }))}
        />
      </Field>
      <Field label="Started" error={form.errors.started_at} help={timezone().replaceAll("_", " ")}>
        <Input type="datetime-local" bind:value={started} />
      </Field>
    </div>
    <Affected bind:monitors={draft.monitor_ids} bind:pages={draft.status_page_ids} errors={form.errors} />
    {#if draft.status_page_ids.length}<Checkbox bind:checked={draft.notify_subscribers}>
        Email the subscribers of these pages
      </Checkbox>{/if}
    <div class="row">
      <Button type="submit" variant="primary" loading={form.busy}>Report incident</Button>
      <Button href="/incidents">Cancel</Button>
    </div>
  </form>
{/if}

<style>
  form {
    max-width: 720px;
    gap: var(--sp-5);
  }
</style>
