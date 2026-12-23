<script lang="ts">
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api } from "../../lib/api";
  import { emailProblem, Form } from "../../lib/form.svelte";
  import { Button, Callout, Field, Input } from "../../ui";

  let email = $state("");
  let sent = $state(false);
  const form = new Form({ inline: true });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    sent = await form.submit(() => api.post("/auth/forgot", { email: email.trim() }), {
      email: emailProblem(email),
    });
  }
</script>

{#if sent}
  <AuthLayout
    title="Check your inbox"
    text="If an account exists for {email.trim()}, you will receive a link to choose a new password."
  >
    <Button href="/login" full>Back to sign in</Button>
  </AuthLayout>
{:else}
  <AuthLayout title="Reset your password" text="Enter the email address of your account.">
    <form class="stack" onsubmit={submit} novalidate>
      {#if form.message}<Callout tone="danger">{form.message}</Callout>{/if}
      <Field label="Email" error={form.errors.email}>
        <Input type="email" bind:value={email} autocomplete="username" autofocus />
      </Field>
      <Button type="submit" variant="primary" loading={form.busy} full>Send reset link</Button>
      <Button variant="ghost" href="/login" full>Back to sign in</Button>
    </form>
  </AuthLayout>
{/if}
