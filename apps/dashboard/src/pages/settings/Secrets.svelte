<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Monitor, Secret } from "../../lib/types";
  import {
    Button,
    confirm,
    CopyButton,
    Dialog,
    EmptyState,
    Field,
    Input,
    Menu,
    Segmented,
    Switch,
    Table,
    Textarea,
    toast,
  } from "../../ui";

  const base = `${session.base}/secrets`;
  const canWrite = session.can("secrets:write");
  const source = new Resource(
    async () => {
      const [secrets, monitors] = await Promise.all([
        all<Secret>(base),
        all<Monitor>(`${session.base}/monitors`),
      ]);
      return { secrets, monitors };
    },
    { collections: ["secrets", "monitors"] },
  );
  let showManaged = $state(false);
  let editing = $state<Secret | "new">();
  let draft = $state({ name: "", description: "", source: "value" as Secret["source"], value: "" });
  const form = new Form();
  function edit(s: Secret | "new") {
    draft =
      s === "new"
        ? { name: "", description: "", source: "value", value: "" }
        : { name: s.name, description: s.description, source: s.source, value: "" };
    form.errors = {};
    editing = s;
  }
  async function save() {
    const target = editing;
    if (!target) return;
    const { value, ...rest } = $state.snapshot(draft);
    const body = { ...rest, name: rest.name.trim(), ...(value ? { value } : {}) };
    const done = await form.submit(
      () => (target === "new" ? api.post(base, body) : api.patch(`${base}/${target.id}`, body)),
      {
        name: required(draft.name, "Enter a name."),
        value: (target === "new" || target.source !== draft.source) && !value && "Enter a value.",
      },
    );
    if (done) {
      if (target !== "new" && value)
        toast.success("New value stored. Monitors use it from their next check.");
      editing = undefined;
      void source.refetch();
    }
  }
  async function remove(s: Secret) {
    const ok = await confirm({
      title: `Delete ${s.name}?`,
      message: "Monitors, automations and channels that refer to it fail from their next run.",
      confirmLabel: "Delete secret",
      danger: true,
    });
    if (!ok) return;
    await api.delete(`${base}/${s.id}`).catch(toast.error);
    void source.refetch();
  }

  let revealing = $state<Secret>();
  let password = $state("");
  let revealed = $state<string>();
  const reveal = new Form();
  function hide() {
    revealing = undefined;
    revealed = undefined;
    password = "";
  }
  const show = () =>
    reveal.submit(
      async () => {
        revealed = (await api.post<{ value: string }>(`${base}/${revealing?.id}/reveal`, { password })).value;
        password = "";
      },
      { password: required(password, "Enter your password.") },
    );
</script>

<Section
  title="Secrets"
  description="Passwords and keys, stored encrypted. Monitors and automations refer to them by name, so you change a value in one place."
>
  {#snippet actions()}{#if canWrite}<Button variant="primary" icon="plus" onclick={() => edit("new")}>
        Create secret
      </Button>{/if}{/snippet}
  <Loadable {source} what="the secrets">
    {#snippet children({ secrets, monitors })}
      {const own = $derived(secrets.filter((s) => !s.monitor_id))}
      {const managed = $derived(secrets.filter((s) => s.monitor_id))}
      <div class="stack">
        {#if own.length || (showManaged && managed.length)}
          <Table caption="Secrets">
            {#snippet head()}<tr>
                <th>Name</th><th class="md">Source</th><th class="lg">Changed</th><th class="md">
                  Last used
                </th><th></th>
              </tr>{/snippet}
            {#each showManaged ? secrets : own as s (s.id)}
              <tr>
                <td>
                  {#if s.monitor_id}<span>
                      Credential of <a href="/monitors/{s.monitor_id}">
                        {monitors.find((m) => m.id === s.monitor_id)?.name ?? "a deleted monitor"}
                      </a>
                    </span>
                  {:else}<code>{s.name}</code>
                    <CopyButton text={`{{secret:${s.name}}}`} label="Copy reference to {s.name}" />{/if}
                  {#if s.description}<div class="small muted">{s.description}</div>{/if}
                </td>
                <td class="md">{s.source === "env" ? "Environment variable" : "Vault"}</td>
                <td class="lg"><TimeAgo at={s.updated_at} /></td>
                <td class="md"><TimeAgo at={s.last_used_at} /></td>
                <td class="actions">
                  <Menu
                    label="Actions for {s.name}"
                    items={[
                      ...(canWrite && !s.monitor_id
                        ? [{ label: "Edit or replace", icon: "edit" as const, onselect: () => edit(s) }]
                        : []),
                      { label: "Reveal", icon: "eye", onselect: () => (revealing = s) },
                      ...(canWrite
                        ? [
                            {
                              label: "Delete",
                              icon: "trash" as const,
                              danger: true,
                              onselect: () => void remove(s),
                            },
                          ]
                        : []),
                    ]}
                  />
                </td>
              </tr>
            {/each}
          </Table>
        {:else}
          <EmptyState
            compact
            title="No secrets yet"
            text="Store a password here once, then insert it with the key button in any monitor or automation."
          />
        {/if}
        {#if managed.length}<Switch
            label="Show credentials entered directly in monitors ({managed.length})"
            bind:checked={showManaged}
          />{/if}
      </div>
    {/snippet}
  </Loadable>
</Section>

<Dialog
  open={editing !== undefined}
  title={editing === "new" ? "Create secret" : "Edit secret"}
  onsubmit={save}
  onclose={() => (editing = undefined)}
>
  <div class="stack">
    <Field label="Name" error={form.errors.name} help="Letters, digits, dots, hyphens and underscores.">
      <Input bind:value={draft.name} mono placeholder="DB_PASSWORD" autofocus />
    </Field>
    <Field label="Description" optional error={form.errors.description}>
      <Input bind:value={draft.description} />
    </Field>
    <Field label="Source" group>
      <Segmented
        label="Source"
        bind:value={draft.source}
        options={[
          { value: "value", label: "Stored in the vault" },
          { value: "env", label: "Environment variable" },
        ]}
      />
    </Field>
    {#if draft.source === "env"}
      <Field
        label="Variable"
        error={form.errors.value}
        help="Read from the environment of the Monitorly server. The name must start with MONITORLY_SECRET_."
      >
        <Input bind:value={draft.value} mono placeholder="MONITORLY_SECRET_DB" />
      </Field>
    {:else}
      <Field
        label="Value"
        error={form.errors.value}
        help={editing !== "new" ? "Leave empty to keep the current value." : undefined}
      >
        <Textarea bind:value={draft.value} mono rows={3} autocomplete="off" spellcheck={false} />
      </Field>
    {/if}
  </div>
  {#snippet footer()}
    <Button onclick={() => (editing = undefined)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>
      {editing === "new" ? "Create secret" : "Save"}
    </Button>
  {/snippet}
</Dialog>

<Dialog
  open={revealing !== undefined}
  title="Reveal {revealing?.name ?? ''}"
  size="sm"
  onsubmit={revealed === undefined ? show : hide}
  onclose={hide}
>
  {#if revealed !== undefined}
    <div class="value"><code>{revealed}</code><CopyButton text={revealed} label="Copy value" /></div>
  {:else}
    <div class="stack">
      <p>Enter your own password to see the value. The audit log records that you looked.</p>
      <Field label="Your password" error={reveal.errors.password}>
        <Input type="password" bind:value={password} autocomplete="current-password" autofocus />
      </Field>
    </div>
  {/if}
  {#snippet footer()}
    {#if revealed !== undefined}<Button type="submit" variant="primary">Close</Button>
    {:else}<Button onclick={hide}>Cancel</Button><Button
        type="submit"
        variant="primary"
        loading={reveal.busy}
      >
        Reveal
      </Button>{/if}
  {/snippet}
</Dialog>

<style>
  .value {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
