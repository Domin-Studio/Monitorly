<script lang="ts">
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api } from "../../lib/api";
  import { emailProblem, Form, MIN_PASSWORD, passwordProblem, required } from "../../lib/form.svelte";
  import { go, route } from "../../lib/location.svelte";
  import { session } from "../../lib/session.svelte";
  import type { AuthConfig, User } from "../../lib/types";
  import { Button, Callout, Field, Input } from "../../ui";

  const invite = route.query.get("invite") ?? undefined;
  let config = $state<AuthConfig>();
  let name = $state("");
  let email = $state(route.query.get("email") ?? "");
  let password = $state("");
  let sentTo = $state("");
  const form = new Form({ inline: true });
  api.get<AuthConfig>("/auth/config").then(
    (value) => (config = value),
    () => {},
  );
  const closed = $derived(config && config.registration !== "open" && !invite);

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    await form.submit(
      async () => {
        const result = await api.post<{ user: User; verification_required: boolean }>("/auth/register", {
          email: email.trim(),
          name: name.trim(),
          password,
          invite,
        });
        if (result.verification_required) {
          sentTo = result.user.email;
          return;
        }
        if (!(await session.load())) {
          await api.post("/auth/login", { email: email.trim(), password }, { allow401: true });
          await session.load();
        }
        await go("/", { replace: true });
      },
      {
        name: required(name, "Enter your name."),
        email: emailProblem(email),
        password: passwordProblem(password),
      },
    );
  }
</script>

{#if sentTo}
  <AuthLayout
    title="Check your inbox"
    text="We sent a link to {sentTo}. Open it to confirm the address, then sign in."
  >
    <Button href="/login" full>Go to sign in</Button>
  </AuthLayout>
{:else if closed}
  <AuthLayout
    title="Registration is closed"
    text="New accounts on this server need an invitation. Ask an organisation admin to send you one."
  >
    <Button href="/login" full>Go to sign in</Button>
  </AuthLayout>
{:else}
  <AuthLayout
    title="Create your account"
    text={invite ? "You join the organisation as soon as the account exists." : undefined}
  >
    <form class="stack" onsubmit={submit} novalidate>
      {#if form.message}<Callout tone="danger">{form.message}</Callout>{/if}
      <Field label="Name" error={form.errors.name}>
        <Input bind:value={name} autocomplete="name" autofocus />
      </Field>
      <Field label="Email" error={form.errors.email}>
        <Input type="email" bind:value={email} autocomplete="username" />
      </Field>
      <Field label="Password" help="At least {MIN_PASSWORD} characters." error={form.errors.password}>
        <Input type="password" bind:value={password} autocomplete="new-password" />
      </Field>
      <Button type="submit" variant="primary" loading={form.busy} full>Create account</Button>
    </form>
    {#snippet footer()}
      Already registered?
      <a href={invite ? `/login?next=${encodeURIComponent(`/invite?token=${invite}`)}` : "/login"}>Sign in</a>
    {/snippet}
  </AuthLayout>
{/if}
