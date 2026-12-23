<script lang="ts">
  import { api, fieldErrors } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import type { Organisation } from "../lib/types";
  import { Button, Field, Input, toast } from "../ui";
  import AuthLayout from "./AuthLayout.svelte";

  let name = $state("");
  let busy = $state(false);
  let errors = $state<Record<string, string>>({});

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (!name.trim()) return void (errors = { name: "Enter a name." });
    busy = true;
    try {
      const org = await api.post<Organisation>("/orgs", { name: name.trim() });
      await session.load();
      session.select(org.id);
    } catch (error) {
      errors = fieldErrors(error);
      if (!errors.name) toast.error(error);
    } finally {
      busy = false;
    }
  }
</script>

<AuthLayout
  title="Create an organisation"
  text="Monitors, status pages and members belong to an organisation. If a colleague already uses Monitorly here, ask for an invitation instead."
>
  <form class="stack" onsubmit={create} novalidate>
    <Field label="Organisation name" error={errors.name}>
      <Input bind:value={name} autocomplete="organization" />
    </Field>
    <Button type="submit" variant="primary" loading={busy} full>Create organisation</Button>
    <Button variant="ghost" onclick={() => session.logout()} full>Sign out</Button>
  </form>
</AuthLayout>
