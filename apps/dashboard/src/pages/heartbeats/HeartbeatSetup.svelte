<script lang="ts">
  import { untrack } from "svelte";
  import DurationInput from "../../components/DurationInput.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import OneTimeSecret from "../../components/OneTimeSecret.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { interval } from "../../lib/format";
  import { newCredentials } from "../../lib/fresh.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import { heartbeatSnippets, SECRET_PLACEHOLDER, TOKEN_PLACEHOLDER } from "../../lib/snippets";
  import type { HeartbeatToken, Monitor } from "../../lib/types";
  import {
    Badge,
    Button,
    Callout,
    CodeBlock,
    confirm,
    Dialog,
    Field,
    Select,
    StatusDot,
    Switch,
    Table,
    toast,
  } from "../../ui";
  import HeartbeatsTab from "../monitors/HeartbeatsTab.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const base = $derived(`${session.base}/monitors/${id}`);
  const monitor = new Resource((signal) => api.get<Monitor>(base, undefined, { signal }), {
    collections: ["monitors", "heartbeats"],
    when: (m) => m.type === "event" || (m.type === "monitor_result" && m.monitor_id === id),
  });
  const tokens = new Resource(() => all<HeartbeatToken>(`${base}/heartbeat-tokens`));
  const canWrite = $derived(session.can("monitors:write"));
  const fresh = $derived(newCredentials.get(id));
  const spec = $derived(monitor.data?.spec.type === "heartbeat" ? monitor.data.spec : undefined);

  let signedChoice = $state<boolean>();
  const signed = $derived(spec?.require_signature || signedChoice === true);
  let language = $state(untrack(() => localStorage.getItem("monitorly.snippet")) ?? "bash");
  const snippets = $derived(
    heartbeatSnippets({
      origin: location.origin,
      monitorId: id,
      token: fresh?.token ?? TOKEN_PLACEHOLDER,
      secret: fresh?.secret ?? SECRET_PLACEHOLDER,
      signed,
      cron: spec?.cron ?? "0 * * * *",
    }),
  );
  const snippet = $derived(snippets.find((s) => s.id === language) ?? snippets[0]);

  let rotating = $state(false);
  let grace = $state<number | null>(86_400);
  const form = new Form();
  async function rotate() {
    const done = await form.submit(async () => {
      const result = await api.post<{ token: string }>(`${base}/heartbeat-tokens`, {
        grace_secs: grace ?? 0,
      });
      newCredentials.set(id, { ...fresh, token: result.token });
    });
    if (done) {
      rotating = false;
      void tokens.refetch();
    }
  }
  async function rotateSecret() {
    const ok = await confirm({
      title: "Create a new signing secret?",
      message: "The current secret stops working at once. Jobs that sign their heartbeats need the new one.",
      confirmLabel: "Create new secret",
      danger: true,
    });
    if (!ok) return;
    try {
      const { signing_secret } = await api.post<{ signing_secret: string }>(`${base}/signing-secret`);
      newCredentials.set(id, { ...fresh, secret: signing_secret });
    } catch (error) {
      toast.error(error);
    }
  }
  async function revoke(token: HeartbeatToken) {
    const ok = await confirm({
      title: "Delete this token?",
      message: `Jobs that use ${token.prefix}… can no longer report.`,
      confirmLabel: "Delete token",
      danger: true,
    });
    if (!ok) return;
    await api.delete(`${base}/heartbeat-tokens/${token.id}`).catch(toast.error);
    void tokens.refetch();
  }
</script>

<Loadable source={monitor} what="the heartbeat">
  {#snippet children(m)}
    <PageHeader title={m.name} parent={{ label: "Heartbeats", href: "/heartbeats" }}>
      {#snippet meta()}<StatusDot status={m.status} label />{/snippet}
      {#snippet actions()}<Button href="/monitors/{id}">Open monitor</Button>{/snippet}
    </PageHeader>
    <div class="stack loose">
      {#if m.status === "pending"}
        <Callout title="Waiting for the first heartbeat">
          The monitor stays pending and sends no alerts until your job reports in once. This page updates by
          itself.
        </Callout>
      {/if}
      {#if fresh?.token || fresh?.secret}
        <div class="secrets">
          {#if fresh.token}<OneTimeSecret label="Token" value={fresh.token} />{/if}
          {#if fresh.secret}<OneTimeSecret label="Signing secret" value={fresh.secret} />{/if}
        </div>
      {/if}

      <Section
        title="Add it to your job"
        description={fresh?.token
          ? "The commands below already contain your token."
          : `Replace ${TOKEN_PLACEHOLDER} with your token. Tokens are shown once, when they are created.`}
      >
        <div class="stack">
          <div class="bar">
            <div class="language">
              <Select
                aria-label="Language or tool"
                bind:value={language}
                options={snippets.map((s) => ({ value: s.id, label: s.name }))}
                onchange={(v) => localStorage.setItem("monitorly.snippet", v)}
              />
            </div>
            <Switch
              label="Signed requests"
              checked={signed}
              disabled={spec?.require_signature}
              onchange={(on) => (signedChoice = on)}
            />
          </div>
          <CodeBlock code={snippet.code} title={snippet.file} copyLabel="Copy {snippet.name} example" />
          {#if snippet.note}<p class="muted small">{snippet.note}</p>{/if}
        </div>
      </Section>

      <Section title="How it works">
        <dl>
          <div>
            <dt><code>/start</code></dt>
            <dd>
              Optional. Marks the beginning, so Monitorly can measure the run time{spec?.max_runtime_secs
                ? ` and notice runs longer than ${interval(spec.max_runtime_secs)}`
                : ""}.
            </dd>
          </div>
          <div>
            <dt><code>/success</code></dt>
            <dd>
              The job is done. The address without a suffix means the same. A non-zero <code>exit_code</code> in
              the body counts as a failure.
            </dd>
          </div>
          <div>
            <dt><code>/fail</code></dt>
            <dd>The job failed. The monitor goes down at once.</dd>
          </div>
          <div>
            <dt>Body</dt>
            <dd>
              Optional JSON with <code>duration_ms</code>, <code>exit_code</code>, <code>message</code> and
              <code>metadata</code>.
            </dd>
          </div>
          {#if signed}
            <div>
              <dt>Signature</dt>
              <dd>
                HMAC-SHA256 of the timestamp in milliseconds, a dot and the exact body, keyed with the signing
                secret, as lower-case hex.
              </dd>
            </div>
          {/if}
        </dl>
      </Section>

      <Section title="Tokens">
        {#snippet actions()}
          {#if canWrite}
            <Button size="sm" onclick={rotateSecret}>New signing secret</Button>
            <Button size="sm" icon="refresh" onclick={() => (rotating = true)}>Rotate token</Button>
          {/if}
        {/snippet}
        <Loadable source={tokens} what="tokens" rows={2}>
          {#snippet children(items)}
            <Table caption="Heartbeat tokens" dense>
              {#snippet head()}<tr><th>Token</th><th>Created</th><th>Last used</th><th></th></tr>{/snippet}
              {#each items as t (t.id)}
                <tr>
                  <td>
                    <code>{t.prefix}…</code>{#if t.expires_at}&nbsp;<Badge tone="degraded">
                        Expires <TimeAgo at={t.expires_at} />
                      </Badge>{/if}
                  </td>
                  <td><TimeAgo at={t.created_at} /></td>
                  <td><TimeAgo at={t.last_used_at} /></td>
                  <td class="actions">
                    {#if canWrite}<Button size="sm" variant="ghost" onclick={() => revoke(t)}>
                        Delete
                      </Button>{/if}
                  </td>
                </tr>
              {/each}
            </Table>
          {/snippet}
        </Loadable>
      </Section>

      <Section title="Received heartbeats"><HeartbeatsTab {base} /></Section>
    </div>
  {/snippet}
</Loadable>

<Dialog
  bind:open={rotating}
  title="Rotate token"
  size="sm"
  onsubmit={rotate}
  description="Creates a new token. The old one keeps working for a while, so you can update your jobs without gaps."
>
  <Field label="Keep the old token for" error={form.errors.grace_secs}>
    <DurationInput bind:value={grace} units={["minutes", "hours", "days"]} />
  </Field>
  {#snippet footer()}
    <Button onclick={() => (rotating = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>Create new token</Button>
  {/snippet}
</Dialog>

<style>
  .secrets {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: var(--sp-4);
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-3) var(--sp-5);
  }
  .language {
    width: 230px;
  }
  dl div {
    display: grid;
    grid-template-columns: 110px minmax(0, 72ch);
    gap: var(--sp-3);
    padding: 7px 0;
    border-bottom: 1px solid var(--border);
  }
</style>
