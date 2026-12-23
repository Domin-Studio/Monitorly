<script lang="ts">
  import Section from "../../components/Section.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { setTimezone } from "../../lib/format";
  import { session } from "../../lib/session.svelte";
  import { theme } from "../../lib/theme.svelte";
  import type { User } from "../../lib/types";
  import { Button, Field, Input, Segmented, toast } from "../../ui";

  let name = $state(session.user?.name ?? "");
  let zone = $state(session.user?.timezone ?? "");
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
</Section>
