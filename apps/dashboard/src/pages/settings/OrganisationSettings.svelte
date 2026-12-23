<script lang="ts">
  import DurationInput from "../../components/DurationInput.svelte";
  import Section from "../../components/Section.svelte";
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { severityNames } from "../../lib/incidents";
  import { session } from "../../lib/session.svelte";
  import type { Organisation } from "../../lib/types";
  import { Button, confirm, Dialog, Field, Input, Segmented, Switch, toast } from "../../ui";

  const org = session.org as Organisation;
  const readOnly = !session.can("org:write");
  let name = $state(org.name);
  let incidents = $state({
    auto_incidents: org.settings.auto_incidents,
    auto_incident_delay_secs: org.settings.auto_incident_delay_secs,
    auto_resolve_incidents: org.settings.auto_resolve_incidents,
    auto_incident_severity: org.settings.auto_incident_severity,
  });
  const naming = new Form();
  const saving = new Form();
  async function save(form: Form, body: Record<string, unknown>, problems = {}) {
    if (
      await form.submit(
        async () => session.updateOrg(await api.patch<Organisation>(session.base, body)),
        problems,
      )
    )
      toast.success("Settings saved.");
  }

  let creating = $state(false);
  let newName = $state("");
  const creator = new Form();
  const create = () =>
    creator.submit(
      async () => {
        const created = await api.post<Organisation>("/orgs", { name: newName.trim() });
        await session.load();
        session.select(created.id);
        location.assign("/");
      },
      { name: required(newName, "Enter a name.") },
    );
  async function remove() {
    const ok = await confirm({
      title: `Delete ${org.name}?`,
      message:
        "This deletes all monitors, results, status pages, incidents and settings of the organisation for every member. It cannot be undone.",
      confirmLabel: "Delete organisation",
      danger: true,
      typeToConfirm: org.name,
    });
    if (!ok) return;
    try {
      await api.delete(session.base);
      location.assign("/");
    } catch (error) {
      toast.error(error);
    }
  }
</script>

<Section split title="Organisation">
  <form
    class="stack"
    novalidate
    onsubmit={(event) => (
      event.preventDefault(),
      void save(naming, { name: name.trim() }, { name: required(name, "Enter a name.") })
    )}
  >
    <Field label="Name" error={naming.errors.name}><Input bind:value={name} disabled={readOnly} /></Field>
    {#if !readOnly}<div>
        <Button type="submit" variant="primary" loading={naming.busy}>Save name</Button>
      </div>{/if}
  </form>
</Section>

<Section
  split
  title="Automatic incidents"
  description="Applies to every monitor that does not set its own rule."
>
  <form
    class="stack"
    novalidate
    onsubmit={(event) => (
      event.preventDefault(),
      void save(saving, { settings: $state.snapshot(incidents) })
    )}
  >
    <Switch
      label="Open an incident when a monitor goes down"
      bind:checked={incidents.auto_incidents}
      disabled={readOnly}
    />
    {#if incidents.auto_incidents}
      <Field
        label="Wait before opening"
        help="Shorter outages do not become an incident."
        error={saving.errors.auto_incident_delay_secs}
      >
        <DurationInput
          bind:value={
            () => incidents.auto_incident_delay_secs, (v) => (incidents.auto_incident_delay_secs = v ?? 0)
          }
          units={["seconds", "minutes", "hours"]}
          disabled={readOnly}
        />
      </Field>
      <Field label="Severity" group>
        <Segmented
          label="Severity"
          bind:value={incidents.auto_incident_severity}
          disabled={readOnly}
          options={(["minor", "major", "critical"] as const).map((s) => ({
            value: s,
            label: severityNames[s],
          }))}
        />
      </Field>
      <Switch
        label="Resolve the incident when the monitor recovers"
        bind:checked={incidents.auto_resolve_incidents}
        disabled={readOnly}
      />
    {/if}
    {#if !readOnly}<div><Button type="submit" variant="primary" loading={saving.busy}>Save</Button></div>{/if}
  </form>
</Section>

<Section split title="More organisations" description="Each has its own monitors, members and status pages.">
  <Button onclick={() => (creating = true)}>Create organisation</Button>
</Section>
{#if session.role === "owner"}
  <Section split title="Delete organisation">
    <Button variant="danger" onclick={remove}>Delete organisation</Button>
  </Section>
{/if}

<Dialog bind:open={creating} title="Create organisation" size="sm" onsubmit={create}>
  <Field label="Name" error={creator.errors.name}><Input bind:value={newName} autofocus /></Field>
  {#snippet footer()}
    <Button onclick={() => (creating = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={creator.busy}>Create organisation</Button>
  {/snippet}
</Dialog>
