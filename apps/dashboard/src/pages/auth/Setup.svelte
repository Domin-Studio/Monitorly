<script lang="ts">
  import { tick } from "svelte";
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api, isApiError } from "../../lib/api";
  import { emailProblem, Form, MIN_PASSWORD, passwordProblem, required } from "../../lib/form.svelte";
  import { go } from "../../lib/location.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Registration, SetupState, TestOutcome } from "../../lib/types";
  import { Button, Callout, Field, Icon, Input, Select, Skeleton, Switch } from "../../ui";
  import SmtpForm, { emptySmtp } from "./SmtpForm.svelte";

  type Step = "admin" | "database" | "address" | "email" | "security" | "finish" | "next";
  const steps: { id: Step; label: string }[] = [
    { id: "admin", label: "Administrator" },
    { id: "database", label: "Database" },
    { id: "address", label: "Address" },
    { id: "email", label: "Email" },
    { id: "security", label: "Security" },
    { id: "finish", label: "Review" },
  ];
  type Engine = "sqlite" | "postgres" | "mysql";
  const engineNames: Record<Engine, string> = {
    sqlite: "SQLite",
    postgres: "PostgreSQL",
    mysql: "MySQL or MariaDB",
  };
  const exampleUrls = {
    sqlite: "sqlite://data/monitorly.db",
    postgres: "postgres://monitorly:password@localhost:5432/monitorly",
    mysql: "mysql://monitorly:password@localhost:3306/monitorly",
  };
  const engineOf = (url: string): Engine =>
    url.startsWith("postgres") ? "postgres" : /^(mysql|mariadb)/.test(url) ? "mysql" : "sqlite";
  let step = $state<Step>("admin");
  let heading = $state<HTMLElement>();
  const index = $derived(steps.findIndex((s) => s.id === step));

  let setup = $state<SetupState>();
  let loadError = $state<Error>();
  let token = $state("");
  let name = $state("");
  let email = $state("");
  let password = $state("");
  let organisation = $state("");
  let engine = $state<Engine>("sqlite");
  let databaseUrl = $state("");
  let publicUrl = $state(location.origin);
  let useEmail = $state(false);
  let smtp = $state(emptySmtp());
  let testTo = $state("");
  let registration = $state<Registration>("invite");
  let allowPrivate = $state(false);
  let test = $state<(TestOutcome & { version?: string }) | undefined>();
  let restarting = $state(false);
  const form = new Form({ inline: true });
  const tester = new Form({ inline: true });

  async function load() {
    loadError = undefined;
    try {
      const state = await api.get<SetupState>("/setup");
      if (!state.needed) return void go("/", { replace: true });
      setup = state;
      databaseUrl = state.defaults.database_url;
      engine = engineOf(databaseUrl);
      publicUrl = state.defaults.public_url || location.origin;
    } catch (error) {
      if (isApiError(error) && error.status === 404) return void go("/login", { replace: true });
      loadError = error as Error;
    }
  }
  void load();

  const problems = $derived<Partial<Record<Step, Record<string, string | undefined>>>>({
    admin: {
      token: required(token, "Copy the setup token from the server log."),
      name: required(name, "Enter your name."),
      email: emailProblem(email),
      password: passwordProblem(password),
      organisation: required(organisation, "Enter a name for your organisation."),
    },
    database: setup?.database_configured
      ? {}
      : { database_url: required(databaseUrl, "Enter a connection URL.") },
    address: {
      public_url: /^https?:\/\/[^/\s]+/.test(publicUrl)
        ? undefined
        : "Enter a full URL, for example https://status.example.com.",
    },
    email: useEmail
      ? {
          "smtp.host": required(smtp.host, "Enter the mail server."),
          "smtp.from": required(smtp.from, "Enter a sender address."),
        }
      : {},
  });

  async function show(next: Step) {
    test = undefined;
    tester.message = "";
    step = next;
    await tick();
    heading?.focus();
  }
  async function forward(event: SubmitEvent) {
    event.preventDefault();
    if (step === "finish") return void install();
    if (await form.submit(async () => {}, problems[step] ?? {})) await show(steps[index + 1].id);
  }

  const testDatabase = () =>
    tester.submit(async () => {
      test = undefined;
      test = await api.post(
        "/setup/test-database",
        { token: token.trim(), database_url: databaseUrl.trim() },
        { allow401: true },
      );
    });
  const testEmail = () =>
    tester.submit(async () => {
      test = undefined;
      test = await api.post(
        "/setup/test-email",
        { token: token.trim(), smtp, to: testTo.trim() || email.trim() },
        { allow401: true },
      );
    });

  async function install() {
    const done = await form.submit(async () => {
      try {
        await api.post(
          "/setup",
          {
            token: token.trim(),
            admin: { email: email.trim(), name: name.trim(), password },
            organisation: organisation.trim(),
            ...(setup?.database_configured ? {} : { database_url: databaseUrl.trim() }),
            public_url: publicUrl.trim().replace(/\/$/, ""),
            ...(useEmail ? { smtp } : {}),
            registration,
            allow_private_targets: allowPrivate,
          },
          { allow401: true },
        );
      } catch (error) {
        // Field errors belong to earlier steps; go to the first one that has any.
        if (isApiError(error)) {
          const keys = Object.keys(error.fields);
          const stepOf = (key: string): Step =>
            /database/.test(key)
              ? "database"
              : /public_url/.test(key)
                ? "address"
                : /smtp/.test(key)
                  ? "email"
                  : "admin";
          if (keys.length) step = stepOf(keys[0]);
        }
        throw error;
      }
      restarting = true;
      await waitUntilReady();
      restarting = false;
    });
    restarting = false;
    if (done) await show("next");
  }

  async function waitUntilReady() {
    const deadline = Date.now() + 60_000;
    while (Date.now() < deadline) {
      await new Promise((resolve) => setTimeout(resolve, 700));
      // The server drops connections while it restarts, so failures are expected here.
      const state = await api
        .get<SetupState>("/setup")
        .catch((error) => (isApiError(error) && error.status === 404 ? { needed: false } : null));
      if (state && !state.needed) {
        await api.post("/auth/login", { email: email.trim(), password }, { allow401: true });
        await session.load();
        return;
      }
    }
    throw new Error("The server did not come back within a minute. Check its log, then reload this page.");
  }
  // API errors use the names of the request body.
  const err = (key: string) => form.errors[key] ?? form.errors[`admin.${key}`];
</script>

{#snippet outcome()}
  {#if tester.message}
    <Callout tone="danger">{tester.message}</Callout>
  {:else if test}
    <Callout tone={test.ok ? "success" : "danger"}>
      {test.message}{#if test.version}{" "}<span class="muted">({test.version})</span>{/if}
    </Callout>
  {/if}
{/snippet}

{#if step === "next"}
  <AuthLayout
    title="Monitorly is ready"
    text="You are signed in as {email}. Three things people usually do next:"
  >
    <ul class="next">
      <li>
        <a href="/monitors/new">
          <strong>Create the first monitor</strong><span>A website, API, port, certificate or cron job.</span>
        </a>
      </li>
      <li>
        <a href="/agents">
          <strong>Install an agent</strong><span>
            Check from other places, and watch hosts, containers and processes.
          </span>
        </a>
      </li>
      <li>
        <a href="/plugins/marketplace">
          <strong>Add plugins</strong><span>More monitor types, notification channels and widgets.</span>
        </a>
      </li>
    </ul>
    <Button href="/" full>Go to the overview</Button>
  </AuthLayout>
{:else}
  <AuthLayout
    wide
    title="Set up Monitorly"
    text="This takes about two minutes. Everything except the database can be changed later."
  >
    {#if loadError}
      <Callout tone="danger" title="The server did not answer">
        {loadError.message}
        {#snippet action()}<Button size="sm" onclick={load}>Try again</Button>{/snippet}
      </Callout>
    {:else if !setup}
      <Skeleton rows={6} height={24} gap={20} />
    {:else}
      <ol class="steps" aria-label="Setup steps">
        {#each steps as item, i (item.id)}
          <li class={{ done: i < index }} aria-current={item.id === step ? "step" : undefined}>
            <button type="button" disabled={i >= index} onclick={() => show(item.id)}>
              {#if i < index}<Icon name="check" />{/if}{item.label}
            </button>
          </li>
        {/each}
      </ol>
      <form class="stack" onsubmit={forward} novalidate>
        <h2 bind:this={heading} tabindex="-1">
          {{
            admin: "Create the first administrator",
            database: "Choose where data is stored",
            address: "Public address",
            email: "Outgoing email",
            security: "Access and network",
            finish: "Review",
            next: "",
          }[step]}
        </h2>
        {#if form.message}<Callout tone="danger">{form.message}</Callout>{/if}

        {#if step === "admin"}
          <Field
            label="Setup token"
            help="Printed in the server log when Monitorly started. It proves that you control the server."
            error={err("token")}
          >
            <Input bind:value={token} mono autocomplete="off" autofocus />
          </Field>
          <div class="form-grid">
            <Field label="Your name" error={err("name")}>
              <Input bind:value={name} autocomplete="name" />
            </Field>
            <Field label="Email" error={err("email")}>
              <Input type="email" bind:value={email} autocomplete="username" />
            </Field>
          </div>
          <Field label="Password" help="At least {MIN_PASSWORD} characters." error={err("password")}>
            <Input type="password" bind:value={password} autocomplete="new-password" />
          </Field>
          <Field
            label="Organisation"
            help="Groups your monitors, status pages and members."
            error={err("organisation")}
          >
            <Input bind:value={organisation} autocomplete="organization" />
          </Field>
        {:else if step === "database"}
          {#if setup.database_configured}
            <Callout>
              The database is configured through the server's environment, so there is nothing to choose here.
            </Callout>
          {:else}
            <Field label="Database">
              <Select
                bind:value={engine}
                options={[
                  { value: "sqlite", label: "SQLite: a single file, no extra service" },
                  { value: "postgres", label: "PostgreSQL: for many monitors or existing infrastructure" },
                  { value: "mysql", label: "MySQL or MariaDB: for existing infrastructure" },
                ]}
                onchange={(next) => {
                  test = undefined;
                  const fallback = setup?.defaults.database_url ?? "";
                  databaseUrl = fallback && engineOf(fallback) === next ? fallback : exampleUrls[next];
                }}
              />
            </Field>
            <Field label="Connection URL" error={err("database_url")}>
              <Input bind:value={databaseUrl} mono autocomplete="off" oninput={() => (test = undefined)} />
            </Field>
            {@render outcome()}
            <div><Button loading={tester.busy} onclick={testDatabase}>Test connection</Button></div>
          {/if}
        {:else if step === "address"}
          <Field
            label="Public URL"
            help="Used in notifications, invitations and heartbeat snippets. Include the port when it is not 80 or 443."
            error={err("public_url")}
          >
            <Input type="url" bind:value={publicUrl} />
          </Field>
          {#if publicUrl.startsWith("http://") && !/\/\/(localhost|127\.|\[::1\])/.test(publicUrl)}
            <Callout tone="warning">
              Without HTTPS, passwords and tokens travel unencrypted. Put a reverse proxy with a certificate
              in front of Monitorly before exposing it.
            </Callout>
          {/if}
        {:else if step === "email"}
          <Switch
            label="Send email"
            help="Needed for password resets, email confirmation, status page subscribers and email alerts."
            bind:checked={useEmail}
          />
          {#if useEmail}
            <SmtpForm bind:smtp errors={form.errors} />
            {@render outcome()}
            <div class="row wrap">
              <div class="to">
                <Input type="email" bind:value={testTo} placeholder={email} aria-label="Send the test to" />
              </div>
              <Button loading={tester.busy} onclick={testEmail} disabled={!smtp.host || !smtp.from}>
                Send test email
              </Button>
            </div>
          {/if}
        {:else if step === "security"}
          <Field label="Who can create accounts">
            <Select
              bind:value={registration}
              options={[
                { value: "invite", label: "People with an invitation" },
                { value: "closed", label: "Nobody" },
                { value: "open", label: "Anyone who can open this page" },
              ]}
            />
          </Field>
          <Switch
            label="Allow monitors to reach private networks"
            help="Turn this on to monitor machines in your own network from the server. Organisation admins still have to allow it for each monitor. Leave it off when people you do not trust can create monitors."
            bind:checked={allowPrivate}
          />
        {:else}
          <dl>
            <div>
              <dt>Administrator</dt>
              <dd>{name}, {email}</dd>
            </div>
            <div>
              <dt>Organisation</dt>
              <dd>{organisation}</dd>
            </div>
            <div>
              <dt>Database</dt>
              <dd>
                {setup.database_configured
                  ? "Configured by the environment"
                  : engineNames[engineOf(databaseUrl)]}
              </dd>
            </div>
            <div>
              <dt>Public URL</dt>
              <dd>{publicUrl}</dd>
            </div>
            <div>
              <dt>Email</dt>
              <dd>{useEmail ? smtp.host : "Off"}</dd>
            </div>
            <div>
              <dt>Registration</dt>
              <dd>{{ invite: "By invitation", closed: "Closed", open: "Open" }[registration]}</dd>
            </div>
            <div>
              <dt>Private networks</dt>
              <dd>{allowPrivate ? "Allowed" : "Blocked"}</dd>
            </div>
          </dl>
          {#if restarting}<p class="muted" role="status">Saved. Waiting for the server to restart.</p>{/if}
        {/if}

        <div class="buttons">
          {#if index > 0}<Button onclick={() => show(steps[index - 1].id)} disabled={form.busy}>
              Back
            </Button>{/if}
          <Button type="submit" variant="primary" loading={form.busy}>
            {step === "finish" ? "Finish setup" : "Continue"}
          </Button>
        </div>
      </form>
    {/if}
  </AuthLayout>
{/if}

<style>
  .steps {
    display: flex;
    gap: 0 var(--sp-4);
    border-bottom: 1px solid var(--border);
    overflow-x: auto;
    scrollbar-width: none;
  }
  .steps button {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 36px;
    padding: 0;
    border: 0;
    background: none;
    font-size: var(--fs-sm);
    color: var(--text-3);
    white-space: nowrap;
  }
  .steps .done button {
    color: var(--text-2);
    cursor: pointer;
  }
  .steps .done :global(svg) {
    color: var(--up);
  }
  .steps li[aria-current] {
    box-shadow: inset 0 -2px var(--accent);
  }
  .steps li[aria-current] button {
    color: var(--text);
    font-weight: 600;
  }
  h2 {
    outline: none;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--sp-2);
    padding-top: var(--sp-4);
  }
  .to {
    width: 240px;
  }
  dl div {
    display: grid;
    grid-template-columns: 150px 1fr;
    gap: var(--sp-3);
    padding: 9px 0;
    border-bottom: 1px solid var(--border);
  }
  dt {
    color: var(--text-2);
  }
  dd {
    overflow-wrap: anywhere;
  }
  .next {
    border-top: 1px solid var(--border);
  }
  .next a {
    display: grid;
    padding: 12px 0;
    border-bottom: 1px solid var(--border);
    color: inherit;
    text-decoration: none;
  }
  .next a:hover strong {
    text-decoration: underline;
  }
  .next strong {
    font-weight: 600;
    color: var(--accent-text);
  }
  .next span {
    color: var(--text-2);
  }
</style>
