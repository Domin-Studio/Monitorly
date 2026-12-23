<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import { api } from "../../lib/api";
  import { emailProblem, Form, required } from "../../lib/form.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { InstanceSettings, Smtp, TestOutcome } from "../../lib/types";
  import { Button, Callout, confirm, Field, Input, toast } from "../../ui";
  import SmtpForm, { emptySmtp } from "../auth/SmtpForm.svelte";

  let smtp = $state<Smtp>(emptySmtp());
  let configured = $state(false);
  const load = async (signal?: AbortSignal) => {
    const settings = await api.get<InstanceSettings>("/admin/settings", undefined, { signal });
    smtp = { ...emptySmtp(), ...settings.smtp };
    configured = settings.smtp !== null;
    return true;
  };
  const source = new Resource(load);
  const form = new Form();
  async function save() {
    const done = await form.submit(() => api.patch("/admin/settings", { smtp: $state.snapshot(smtp) }), {
      "smtp.host": required(smtp.host, "Enter the host."),
      "smtp.from": required(smtp.from, "Enter a sender."),
    });
    if (done) {
      configured = true;
      toast.success("Mail server saved. Send a test message to check it.");
    }
  }
  async function turnOff() {
    const ok = await confirm({
      title: "Turn email off?",
      message:
        "Password resets, invitations and email channels stop working until you enter a mail server again.",
      confirmLabel: "Turn email off",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.patch("/admin/settings", { smtp: null });
      await source.refetch();
    } catch (error) {
      toast.error(error);
    }
  }
  let to = $state(session.user?.email ?? "");
  let result = $state<TestOutcome>();
  const tester = new Form();
  const test = () => (
    (result = undefined),
    tester.submit(
      async () => (result = await api.post<TestOutcome>("/admin/settings/test-email", { to: to.trim() })),
      { to: emailProblem(to) },
    )
  );
</script>

<Loadable {source} what="the mail settings">
  {#snippet children(_)}
    <Section
      split
      title="Mail server"
      description="Used for alerts, invitations, password resets and status page subscribers."
    >
      <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
        <SmtpForm bind:smtp errors={form.errors} />
        <div class="row">
          <Button type="submit" variant="primary" loading={form.busy}>Save mail server</Button>
          {#if configured}<Button onclick={turnOff}>Turn email off</Button>{/if}
        </div>
      </form>
    </Section>
    <Section split title="Test message" description="Uses the saved settings.">
      <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void test())}>
        <Field label="Send to" error={tester.errors.to}><Input type="email" bind:value={to} /></Field>
        {#if result}<Callout tone={result.ok ? "success" : "danger"}>{result.message}</Callout>{/if}
        <div>
          <Button type="submit" icon="send" disabled={!configured} loading={tester.busy}>
            Send test message
          </Button>
        </div>
      </form>
    </Section>
  {/snippet}
</Loadable>
