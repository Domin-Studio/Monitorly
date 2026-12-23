<script lang="ts">
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { move } from "../../lib/overview";
  import { session } from "../../lib/session.svelte";
  import type { MonitorGroup } from "../../lib/types";
  import { Button, confirm, Dialog, Field, IconButton, Input, toast } from "../../ui";

  interface Props {
    open: boolean;
    groups: MonitorGroup[];
    onchange: () => void;
  }
  let { open = $bindable(), groups, onchange }: Props = $props();
  const base = session.base;
  let editing = $state<string | "new">();
  let name = $state("");
  let description = $state("");
  const form = new Form();

  function edit(group?: MonitorGroup) {
    editing = group?.id ?? "new";
    name = group?.name ?? "";
    description = group?.description ?? "";
    form.errors = {};
  }
  async function save() {
    const body = { name: name.trim(), description: description.trim() };
    const done = await form.submit(
      () =>
        editing === "new"
          ? api.post(`${base}/groups`, { ...body, position: groups.length })
          : api.patch(`${base}/groups/${editing}`, body),
      { name: required(name, "Enter a name.") },
    );
    if (done) {
      editing = undefined;
      onchange();
    }
  }
  async function reorder(from: number, to: number) {
    try {
      await Promise.all(
        move(groups, from, to).flatMap((g, position) =>
          g.position === position ? [] : [api.patch(`${base}/groups/${g.id}`, { position })],
        ),
      );
    } catch (error) {
      toast.error(error);
    }
    onchange();
  }
  async function remove(group: MonitorGroup) {
    const ok = await confirm({
      title: `Delete ${group.name}?`,
      message: "Its monitors stay and move to “Without group”.",
      confirmLabel: "Delete group",
      danger: true,
    });
    if (!ok) return;
    await api.delete(`${base}/groups/${group.id}`).catch(toast.error);
    onchange();
  }
</script>

{#snippet editor()}
  <form
    class="edit"
    novalidate
    onsubmit={(event) => {
      event.preventDefault();
      void save();
    }}
  >
    <div class="form-grid">
      <Field label="Name" error={form.errors.name}><Input bind:value={name} autofocus /></Field>
      <Field label="Description" optional><Input bind:value={description} /></Field>
    </div>
    <div class="row">
      <Button size="sm" type="submit" variant="primary" loading={form.busy}>Save group</Button>
      <Button size="sm" variant="ghost" onclick={() => (editing = undefined)}>Cancel</Button>
    </div>
  </form>
{/snippet}

<Dialog
  bind:open
  title="Groups"
  description="Groups structure the monitor list, notification rules and analytics."
>
  <ul>
    {#each groups as group, i (group.id)}
      <li>
        {#if editing === group.id}
          {@render editor()}
        {:else}
          <div class="row">
            <div class="grow">
              <div class="name">{group.name}</div>
              {#if group.description}<div class="muted small">{group.description}</div>{/if}
            </div>
            <IconButton
              size="sm"
              icon="arrow-up"
              label="Move {group.name} up"
              disabled={i === 0}
              onclick={() => reorder(i, i - 1)}
            />
            <IconButton
              size="sm"
              icon="arrow-down"
              label="Move {group.name} down"
              disabled={i === groups.length - 1}
              onclick={() => reorder(i, i + 1)}
            />
            <IconButton size="sm" icon="edit" label="Edit {group.name}" onclick={() => edit(group)} />
            <IconButton
              size="sm"
              icon="trash"
              danger
              label="Delete {group.name}"
              onclick={() => remove(group)}
            />
          </div>
        {/if}
      </li>
    {:else}
      {#if editing !== "new"}<li class="muted">No groups yet.</li>{/if}
    {/each}
    {#if editing === "new"}<li>{@render editor()}</li>{/if}
  </ul>
  {#if editing !== "new"}
    <div class="add"><Button icon="plus" onclick={() => edit()}>Add group</Button></div>
  {/if}
</Dialog>

<style>
  li {
    padding: 8px 0;
    border-bottom: 1px solid var(--border);
  }
  .name {
    font-weight: 500;
  }
  .edit {
    display: grid;
    gap: var(--sp-3);
    padding: var(--sp-2) 0;
  }
  .add {
    padding-top: var(--sp-4);
  }
</style>
