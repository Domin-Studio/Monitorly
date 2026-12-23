<script lang="ts">
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api, isApiError } from "../../lib/api";
  import { emailProblem, Form, required } from "../../lib/form.svelte";
  import { go, route } from "../../lib/location.svelte";
  import { safeNext } from "../../lib/router";
  import { session } from "../../lib/session.svelte";
  import type { AuthConfig, User } from "../../lib/types";
  import { Button, Callout, Field, Input, Select, toast } from "../../ui";

  let config = $state<AuthConfig>();
  let provider = $state("");
  let email = $state("");
  let password = $state("");
  let code = $state("");
  let step = $state<"password" | "code">("password");
  let unverified = $state(false);
  const form = new Form({ inline: true });

  api.get<AuthConfig>("/auth/config").then(
    (value) => (config = value),
    () => {}, // Signing in with a password works without it.
  );
  const forward = safeNext(route.query.get("next"));
  if (session.user) void go(forward, { replace: true });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    unverified = false;
    await form.submit(
      async () => {
        try {
          await api.post<{ user: User }>(
            "/auth/login",
            {
              email: email.trim(),
              password,
              ...(step === "code" ? { code: code.trim() } : {}),
              ...(provider ? { provider } : {}),
            },
            { allow401: true },
          );
        } catch (error) {
          if (isApiError(error, "totp_required") && step === "password") {
            step = "code";
            return;
          }
          unverified = isApiError(error, "email_unverified");
          throw error;
        }
        await session.load();
        await go(forward, { replace: true });
      },
      step === "code"
        ? { code: required(code, "Enter the code from your authenticator app.") }
        : {
            // Plugins may use other identifiers than email addresses.
            email: provider ? required(email, "Enter your user name.") : emailProblem(email),
            password: required(password, "Enter your password."),
          },
    );
  }
  async function resend() {
    await api.post("/auth/resend-verification", { email: email.trim() });
    toast.success("If the account exists, a new confirmation email is on its way.");
  }
</script>

<AuthLayout
  title={step === "code" ? "Two-factor code" : "Sign in"}
  text={step === "code"
    ? "Enter the six digits from your authenticator app, or one of your recovery codes."
    : undefined}
>
  <form class="stack" onsubmit={submit} novalidate>
    {#if form.message}
      <Callout tone="danger">
        {form.message}
        {#if unverified}
          <button type="button" class="inline" onclick={() => resend().catch(toast.error)}>
            Send the email again
          </button>
        {/if}
      </Callout>
    {/if}
    {#if step === "password"}
      {#if config?.auth_plugins.length}
        <Field label="Sign in with">
          <Select
            bind:value={provider}
            options={[
              { value: "", label: "Monitorly account" },
              ...config.auth_plugins.map((p) => ({ value: p.id, label: p.name })),
            ]}
          />
        </Field>
      {/if}
      <Field label={provider ? "User name" : "Email"} error={form.errors.email}>
        <Input type={provider ? "text" : "email"} bind:value={email} autocomplete="username" autofocus />
      </Field>
      <Field label="Password" error={form.errors.password}>
        {#snippet action()}
          {#if config?.email_enabled && !provider}<a class="small" href="/forgot-password">
              Forgot password?
            </a>{/if}
        {/snippet}
        <Input type="password" bind:value={password} autocomplete="current-password" />
      </Field>
      <Button type="submit" variant="primary" loading={form.busy} full>Sign in</Button>
    {:else}
      <Field label="Code" error={form.errors.code}>
        <Input bind:value={code} autocomplete="one-time-code" mono autofocus />
      </Field>
      <Button type="submit" variant="primary" loading={form.busy} full>Continue</Button>
      <Button
        variant="ghost"
        full
        onclick={() => {
          step = "password";
          code = "";
          form.message = "";
        }}
      >
        Back
      </Button>
    {/if}
  </form>
  {#snippet footer()}
    {#if config?.registration === "open"}No account yet? <a href="/register">Create one</a>{/if}
  {/snippet}
</AuthLayout>

<style>
  .inline {
    padding: 0;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }
</style>
