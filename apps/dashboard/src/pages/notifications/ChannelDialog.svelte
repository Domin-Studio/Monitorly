<script lang="ts">
  import { untrack } from "svelte";
  import SecretInput from "../../components/SecretInput.svelte";
  import { api } from "../../lib/api";
  import { channelConfig, channelDefaults, channelProblems, fieldHelp } from "../../lib/channels";
  import { Form, required } from "../../lib/form.svelte";
  import { session } from "../../lib/session.svelte";
  import type { ChannelKind, NotificationChannel, TestOutcome } from "../../lib/types";
  import {
    Button,
    Callout,
    Checkbox,
    Dialog,
    Field,
    Input,
    Select,
    Switch,
    TagInput,
    Textarea,
    toast,
  } from "../../ui";

  interface Props {
    kinds: ChannelKind[];
    /** `new` creates a channel. */
    target: NotificationChannel | "new" | undefined;
    onsaved: () => void;
  }
  let { kinds, target = $bindable(), onsaved }: Props = $props();
  let kind = $state<ChannelKind>();
  let name = $state("");
  let config = $state<Record<string, any>>({});
  let allowPrivate = $state(false);
  let result = $state<TestOutcome>();
  let snapshot = $state("");
  const form = new Form();
  const tester = new Form();
  const base = $derived(`${session.base}/channels`);

  // Only a new target resets the form; the form's own state must not.
  $effect.pre(() => {
    if (target) untrack(reset);
  });
  const current = () => JSON.stringify([config, allowPrivate]);
  /** Requests to an address the user enters; the others go to a fixed service. */
  const reachesAnywhere = $derived(
    !!kind?.fields.some((f) => ["url", "webhook_url", "server_url"].includes(f.name)),
  );
  function reset() {
    result = undefined;
    form.errors = {};
    if (!target || target === "new") {
      kind = undefined;
      name = "";
      config = {};
      allowPrivate = false;
    } else {
      const channel = target;
      kind = kinds.find((k) => k.kind === channel.kind);
      name = channel.name;
      allowPrivate = channel.allow_private;
      config = { ...(kind ? channelDefaults(kind) : {}), ...$state.snapshot(channel.config) };
    }
    snapshot = current();
  }
  function choose(k: ChannelKind) {
    kind = k;
    name = k.name;
    config = channelDefaults(k);
  }
  const problems = () => (kind ? channelProblems(kind, config) : {});

  const changed = $derived(current() !== snapshot);
  /** Stored credentials are masked here, so an existing channel is saved first and then tested by the server. */
  async function test() {
    const k = kind;
    if (!k || !target) return;
    result = undefined;
    const existing = target === "new" ? undefined : target.id;
    await tester.submit(async () => {
      if (existing && changed) {
        config = {
          ...config,
          ...(
            await api.patch<NotificationChannel>(`${base}/${existing}`, {
              config: channelConfig(k, $state.snapshot(config)),
              allow_private: allowPrivate,
            })
          ).config,
        };
        snapshot = current();
      }
      result = await api.post<TestOutcome>(
        existing ? `${base}/${existing}/test` : `${base}/test`,
        existing
          ? undefined
          : {
              kind: k.kind,
              config: channelConfig(k, $state.snapshot(config)),
              allow_private: allowPrivate,
            },
      );
      if (existing) onsaved();
    }, problems());
    form.errors = tester.errors;
  }
  async function save() {
    const k = kind;
    if (!k || !target) return;
    const body = {
      name: name.trim(),
      kind: k.kind,
      config: channelConfig(k, $state.snapshot(config)),
      allow_private: allowPrivate,
    };
    const done = await form.submit(
      () =>
        target === "new"
          ? api.post(base, { ...body, enabled: true })
          : api.patch(`${base}/${(target as NotificationChannel).id}`, body),
      {
        channel_name: required(name, "Enter a name."),
        ...problems(),
      },
    );
    if (done) {
      toast.success(
        target === "new" ? "Channel created. Add it to a rule to receive alerts." : "Channel saved.",
      );
      target = undefined;
      onsaved();
    }
  }
</script>

<Dialog
  open={target !== undefined}
  title={target !== "new" ? "Edit channel" : kind ? `Create ${kind.name} channel` : "Create channel"}
  description={kind?.description}
  size={kind ? "md" : "lg"}
  onsubmit={kind ? save : undefined}
  onclose={() => (target = undefined)}
>
  {#if !kind}
    <ul class="kinds">
      {#each kinds as k (k.kind)}
        <li>
          <button type="button" onclick={() => choose(k)}>
            <span class="name">{k.name}</span><span class="small muted">{k.description}</span>
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <div class="stack">
      <Field label="Name" error={form.errors.channel_name}><Input bind:value={name} /></Field>
      {#each kind.fields as f (f.name)}
        {#if f.type === "bool"}
          <Switch label={f.label} help={fieldHelp(f)} bind:checked={config[f.name]} />
        {:else}
          <Field
            label={f.label}
            help={fieldHelp(f)}
            optional={!f.required}
            error={form.errors[f.name] ?? form.errors[`config.${f.name}`]}
          >
            {#if f.type === "select"}
              <Select
                bind:value={config[f.name]}
                options={(f.options ?? []).map((o) => ({
                  value: o,
                  label: o.length < 3 ? o.toUpperCase() : o.charAt(0).toUpperCase() + o.slice(1),
                }))}
              />
            {:else if f.type === "list"}<TagInput
                bind:values={config[f.name]}
                placeholder={f.name === "to" ? "name@example.com" : "Add an entry"}
              />
            {:else if f.type === "number"}<Input type="number" bind:value={config[f.name]} />
            {:else if f.sensitive || f.type === "password"}<SecretInput
                sensitive
                multiline={f.type === "textarea"}
                bind:value={config[f.name]}
              />
            {:else if f.type === "textarea"}<Textarea bind:value={config[f.name]} rows={4} mono />
            {:else}<Input bind:value={config[f.name]} />{/if}
          </Field>
        {/if}
      {/each}
      {#if reachesAnywhere && session.can("org:write")}
        <Checkbox
          bind:checked={allowPrivate}
          label="Allow private and loopback addresses"
          help="Needed for a service in your own network. The instance settings must permit it as well."
        />
      {/if}
      {#if result}<Callout
          tone={result.ok ? "success" : "danger"}
          title={result.ok ? "Test message sent" : "The test message could not be sent"}
        >
          {result.message}
        </Callout>{/if}
    </div>
  {/if}
  {#snippet footer()}
    {#if kind}
      {#if target === "new"}<Button variant="ghost" icon="arrow-left" onclick={() => (kind = undefined)}>
          Other type
        </Button>{/if}
      <Button icon="send" loading={tester.busy} onclick={test}>
        {target !== "new" && changed ? "Save and send test" : "Send test"}
      </Button>
      <span class="grow"></span>
      <Button type="submit" variant="primary" loading={form.busy}>
        {target === "new" ? "Create channel" : "Save"}
      </Button>
    {:else}<Button onclick={() => (target = undefined)}>Cancel</Button>{/if}
  {/snippet}
</Dialog>

<style>
  .kinds {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: 2px 12px;
  }
  .kinds button {
    display: grid;
    width: 100%;
    height: 100%;
    align-content: start;
    padding: 9px 10px;
    border: 0;
    border-radius: var(--radius);
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .kinds button:hover {
    background: var(--surface-hover);
  }
  .name {
    font-weight: 600;
  }
</style>
