<script lang="ts">
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api } from "../../lib/api";
  import { Form, MIN_PASSWORD, passwordProblem } from "../../lib/form.svelte";
  import { go, route } from "../../lib/location.svelte";
  import { Button, Callout, Field, Input, toast } from "../../ui";

  const token = route.query.get("token") ?? "";
  let password = $state("");
  const form = new Form({ inline: true });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const done = await form.submit(() => api.post("/auth/reset", { token, password }, { allow401: true }), {
      password: passwordProblem(password),
    });
    if (!done) return;
    toast.success("Password changed. Sign in with the new one.");
    await go("/login", { replace: true });
  }
</script>

{#if token}
  <AuthLayout title="Choose a new password">
    <form class="stack" onsubmit={submit} novalidate>
      {#if form.message}
        <Callout tone="danger">{form.message} <a href="/forgot-password">Request a new link</a></Callout>
      {/if}
      <Field label="New password" help="At least {MIN_PASSWORD} characters." error={form.errors.password}>
        <Input type="password" bind:value={password} autocomplete="new-password" autofocus />
      </Field>
      <Button type="submit" variant="primary" loading={form.busy} full>Save password</Button>
    </form>
  </AuthLayout>
{:else}
  <AuthLayout
    title="Link incomplete"
    text="The address has no reset token. Open the link from the email again."
  >
    <Button href="/forgot-password" full>Request a new link</Button>
  </AuthLayout>
{/if}
