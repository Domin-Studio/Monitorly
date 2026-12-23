<script lang="ts">
  import Section from "../../components/Section.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { setTimezone } from "../../lib/format";
  import { session } from "../../lib/session.svelte";
  import { PRESETS } from "../../lib/colours";
  import { BUILT_IN, theme } from "../../lib/theme.svelte";
  import type { User } from "../../lib/types";
  import { Button, Field, Input, Segmented, Select, toast } from "../../ui";

  let name = $state(session.user?.name ?? "");
  let zone = $state(session.user?.timezone ?? "");
  /** A theme of another organisation is not in effect here. */
  const chosen = $derived(
    [BUILT_IN, ...PRESETS.map((p) => p.choice), ...theme.saved.map((t) => t.id)].includes(theme.colours)
      ? theme.colours
      : "",
  );
  const form = new Form();
  async function save() {
    const done = await form.submit(
      async () => {
        const user = await api.patch<User>("/me", { name: name.trim(), timezone: zone });
        session.user = user;
        setTimezone(user.timezone);
      },
      { name: required(name, "Enter your name.") },
    );
    if (done) toast.success("Profile saved.");
  }
</script>

<Section split title="Profile" description="Your name appears next to incident updates and in the audit log.">
  <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
    <Field label="Name" error={form.errors.name}><Input bind:value={name} autocomplete="name" /></Field>
    <Field label="Email"><Input value={session.user?.email} disabled /></Field>
    <Field label="Time zone" help="All times are shown in this zone." error={form.errors.timezone}>
      <TimezoneSelect bind:value={zone} emptyLabel="Same as this browser" />
    </Field>
    <div><Button type="submit" variant="primary" loading={form.busy}>Save profile</Button></div>
  </form>
</Section>
<Section split title="Appearance" description="Applies to this browser.">
  <div class="stack">
    <Segmented
      label="Theme"
      value={theme.choice}
      onchange={(v) => theme.set(v)}
      options={[
        { value: "light", label: "Light", icon: "sun" },
        { value: "dark", label: "Dark", icon: "moon" },
        { value: "system", label: "System", icon: "system" },
      ]}
    />
    <Field label="Colours">
      <Select
        value={chosen}
        onchange={(v) => theme.setColours(v)}
        options={[
          { value: "", label: "Default of the organisation" },
          { value: BUILT_IN, label: "Monitorly" },
          ...PRESETS.map((p) => ({ value: p.choice, label: p.name, group: "Included" })),
          ...theme.saved.map((t) => ({ value: t.id, label: t.name, group: "Your organisation" })),
        ]}
      />
    </Field>
    {#if session.org}<p class="small muted">
        <a href="/settings/themes">Create themes</a> with your own colours for everyone in {session.org.name}.
      </p>{/if}
  </div>
</Section>
