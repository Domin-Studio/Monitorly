<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form, passwordProblem, required } from "../../lib/form.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Session } from "../../lib/types";
  import { describeClient } from "../../lib/useragent";
  import {
    Badge,
    Button,
    CodeBlock,
    confirm,
    CopyButton,
    Dialog,
    Field,
    Input,
    StatusDot,
    Table,
    toast,
  } from "../../ui";

  let current = $state("");
  let password = $state("");
  const form = new Form();
  async function change() {
    const done = await form.submit(() => api.post("/me/password", { current, password }), {
      current: required(current, "Enter your current password."),
      password: passwordProblem(password),
    });
    if (done) {
      current = password = "";
      toast.success("Password changed. Your other sessions were signed out.");
      void sessions.refetch();
    }
  }

  const sessions = new Resource(() => all<Session>("/me/sessions"));
  async function end(s?: Session) {
    if (
      !s &&
      !(await confirm({
        title: "Sign out everywhere else?",
        message: "All sessions except this one end.",
        confirmLabel: "Sign out others",
      }))
    )
      return;
    await api.delete(s ? `/me/sessions/${s.id}` : "/me/sessions").catch(toast.error);
    void sessions.refetch();
  }

  type Step = "password" | "scan" | "codes" | "disable";
  let step = $state<Step>();
  let secret = $state("");
  let code = $state("");
  let setup = $state<{ secret: string; otpauth_url: string; qr_svg: string }>();
  let recovery = $state<string[]>([]);
  const totp = new Form();
  // As an image the markup cannot run anything, whatever it contains.
  const qr = $derived(setup ? `data:image/svg+xml;utf8,${encodeURIComponent(setup.qr_svg)}` : "");
  function open(next: Step) {
    secret = code = "";
    setup = undefined;
    totp.errors = {};
    step = next;
  }
  function close() {
    step = undefined;
    setup = undefined;
    recovery = [];
    secret = "";
  }
  const start = () =>
    totp.submit(
      async () => {
        setup = await api.post("/me/totp/start", { password: secret });
        step = "scan";
      },
      { password: required(secret, "Enter your password.") },
    );
  const verify = () =>
    totp.submit(
      async () => {
        recovery = (
          await api.post<{ recovery_codes: string[] }>("/me/totp/confirm", { code: code.replace(/\s/g, "") })
        ).recovery_codes;
        if (session.user) session.user = { ...session.user, totp_enabled: true };
        step = "codes";
      },
      { code: /^\d{6}$/.test(code.replace(/\s/g, "")) ? undefined : "Enter the six digits from the app." },
    );
  const disable = () =>
    totp.submit(
      async () => {
        await api.post("/me/totp/disable", { password: secret, code: code.replace(/\s/g, "") });
        if (session.user) session.user = { ...session.user, totp_enabled: false };
        toast.success("Two-factor authentication is off.");
        close();
      },
      { password: required(secret, "Enter your password."), code: required(code, "Enter a code.") },
    );
</script>

<Section split title="Password">
  <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void change())}>
    <Field label="Current password" error={form.errors.current}>
      <Input type="password" bind:value={current} autocomplete="current-password" />
    </Field>
    <Field label="New password" help="At least 10 characters." error={form.errors.password}>
      <Input type="password" bind:value={password} autocomplete="new-password" />
    </Field>
    <div><Button type="submit" variant="primary" loading={form.busy}>Change password</Button></div>
  </form>
</Section>

<Section
  split
  title="Two-factor authentication"
  description="Asks for a code from an app on your phone when you sign in."
>
  <div class="row wrap">
    <StatusDot
      status={session.user?.totp_enabled ? "up" : "paused"}
      label={session.user?.totp_enabled ? "On" : "Off"}
    />
    {#if session.user?.totp_enabled}<Button onclick={() => open("disable")}>Turn off</Button>{:else}<Button
        variant="primary"
        onclick={() => open("password")}
      >
        Set up
      </Button>{/if}
  </div>
</Section>

<Section split title="Sessions" description="Browsers in which you are signed in.">
  <Loadable source={sessions} what="your sessions" rows={3}>
    {#snippet children(items)}
      <div class="stack">
        <Table caption="Sessions" dense>
          {#snippet head()}<tr>
              <th>Browser</th><th class="md">Address</th><th>Last active</th><th></th>
            </tr>{/snippet}
          {#each items as s (s.id)}
            <tr>
              <td>
                {describeClient(s.user_agent)}{#if s.current}&nbsp;<Badge tone="accent">This one</Badge>{/if}
              </td>
              <td class="md num">{s.ip}</td>
              <td><TimeAgo at={s.last_seen_at} /></td>
              <td class="actions">
                {#if !s.current}<Button size="sm" variant="ghost" onclick={() => end(s)}>
                    Sign out
                  </Button>{/if}
              </td>
            </tr>
          {/each}
        </Table>
        {#if items.length > 1}<div><Button onclick={() => end()}>Sign out everywhere else</Button></div>{/if}
      </div>
    {/snippet}
  </Loadable>
</Section>

<Dialog
  open={step !== undefined}
  title={{
    password: "Set up two-factor authentication",
    scan: "Scan the code",
    codes: "Save your recovery codes",
    disable: "Turn off two-factor authentication",
  }[step ?? "password"]}
  size="sm"
  persistent={step === "codes"}
  onclose={close}
  onsubmit={step === "password" ? start : step === "scan" ? verify : step === "disable" ? disable : close}
>
  <div class="stack">
    {#if step === "password" || step === "disable"}
      <Field label="Your password" error={totp.errors.password}>
        <Input type="password" bind:value={secret} autocomplete="current-password" autofocus />
      </Field>
    {/if}
    {#if step === "scan" && setup}
      <p>Open an authenticator app, scan this code and enter the six digits it shows.</p>
      <img src={qr} alt="QR code with the setup key" width="196" height="196" />
      <p class="small">
        No camera? Enter this key: <code class="key">{setup.secret}</code>
        <CopyButton text={setup.secret} label="Copy key" />
      </p>
    {/if}
    {#if step === "scan" || step === "disable"}
      <Field
        label={step === "scan" ? "Code from the app" : "Code from the app or a recovery code"}
        error={totp.errors.code}
      >
        <Input
          bind:value={code}
          mono
          inputmode={step === "scan" ? "numeric" : undefined}
          autocomplete="one-time-code"
        />
      </Field>
    {/if}
    {#if step === "codes"}
      <p>
        Each code signs you in once if you lose your phone. Keep them in a password manager. They are not
        shown again.
      </p>
      <CodeBlock code={recovery.join("\n")} title="Recovery codes" copyLabel="Copy recovery codes" />
    {/if}
  </div>
  {#snippet footer()}
    {#if step === "codes"}<Button type="submit" variant="primary">I have saved the codes</Button>
    {:else}
      <Button onclick={close}>Cancel</Button>
      <Button type="submit" variant={step === "disable" ? "danger" : "primary"} loading={totp.busy}>
        {step === "password" ? "Continue" : step === "scan" ? "Turn on" : "Turn off"}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  img {
    padding: 8px;
    border-radius: var(--radius);
    background: #fff;
    border: 1px solid var(--border);
    justify-self: center;
  }
  .key {
    overflow-wrap: anywhere;
  }
</style>
