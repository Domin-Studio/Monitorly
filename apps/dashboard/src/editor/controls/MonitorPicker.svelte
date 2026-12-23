<script lang="ts">
  import { Button, Field, Icon, Input, PickList, Popover, StatusDot } from "../../ui";
  import type { MonitorRef } from "../model/types";
  import { useEditor } from "../store.svelte";
  import ListEditor from "./ListEditor.svelte";

  interface Props {
    label: string;
    help?: string;
    monitors: MonitorRef[];
    /** Public names and descriptions can be set. */
    details?: boolean;
    empty?: string;
    max?: number;
    onchange: (monitors: MonitorRef[]) => void;
  }
  let {
    label,
    help,
    monitors,
    details = false,
    empty = "No monitors chosen yet.",
    max = 300,
    onchange,
  }: Props = $props();
  const store = useEditor();
  let open = $state<number>();

  const byId = $derived(new Map(store.monitors.map((m) => [m.id, m])));
  const groups = $derived(new Map(store.groups.map((g) => [g.id, g.name])));
  const full = $derived(monitors.length >= max);
  const items = $derived(
    store.monitors.map((m) => ({
      id: m.id,
      label: m.name,
      group: (m.group_id && groups.get(m.group_id)) || undefined,
      hint: m.enabled ? undefined : "Paused",
      disabled: full && !monitors.some((ref) => ref.id === m.id),
    })),
  );
  const nameOf = (ref: MonitorRef) => ref.label || byId.get(ref.id)?.name || "Deleted monitor";

  /** Keeps order and labels of what stays, and appends what is new. */
  function choose(ids: string[]) {
    const kept = monitors.filter((m) => ids.includes(m.id));
    const known = new Set(kept.map((m) => m.id));
    store.seal();
    onchange(
      [
        ...kept,
        ...ids.filter((id) => !known.has(id)).map((id) => ({ id, label: "", description: "" })),
      ].slice(0, max),
    );
  }
</script>

<Field {label} {help} group>
  <div class="picker">
    <ListEditor
      items={monitors}
      name={nameOf}
      {empty}
      onchange={(next) => {
        open = undefined;
        onchange(next);
      }}
    >
      {#snippet item(ref, i, patch)}
        {const monitor = $derived(byId.get(ref.id))}
        {#if details}
          <button
            type="button"
            class="line"
            aria-expanded={open === i}
            onclick={() => (open = open === i ? undefined : i)}
          >
            {#if monitor}<StatusDot status={monitor.status} />{/if}
            <span class={["truncate grow", !monitor && "gone"]}>{nameOf(ref)}</span>
            <Icon name={open === i ? "chevron-up" : "chevron-down"} />
          </button>
          {#if open === i}
            <div class="details">
              <Input
                aria-label="Public name of {nameOf(ref)}"
                placeholder={monitor?.name ?? "Public name"}
                id={undefined}
                bind:value={
                  () => ref.label,
                  (v) => onchange(monitors.map((m, n) => (n === i ? { ...m, label: String(v) } : m)))
                }
              />
              <Input
                aria-label="Description of {nameOf(ref)}"
                placeholder="Description, optional"
                id={undefined}
                bind:value={() => ref.description, (v) => patch({ description: String(v) })}
              />
            </div>
          {/if}
        {:else}
          <span class="line">
            {#if monitor}<StatusDot status={monitor.status} />{/if}
            <span class={["truncate", !monitor && "gone"]}>{nameOf(ref)}</span>
          </span>
        {/if}
      {/snippet}
    </ListEditor>
    <Popover label="Choose monitors" placement="bottom-end">
      {#snippet trigger(props)}
        <Button size="sm" icon="plus" {...props}>Choose monitors</Button>
      {/snippet}
      {#snippet children()}
        <div class="choices">
          <PickList
            {items}
            label="Monitors"
            empty="There are no monitors in this organisation yet."
            bind:selected={() => monitors.map((m) => m.id), choose}
          />
        </div>
      {/snippet}
    </Popover>
  </div>
</Field>

<style>
  .picker {
    display: grid;
    gap: var(--sp-2);
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    min-height: 28px;
    padding: 0 4px;
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    text-align: left;
  }
  button.line {
    cursor: pointer;
  }
  button.line:hover {
    background: var(--surface-hover);
  }
  .gone {
    color: var(--down);
  }
  .details {
    display: grid;
    gap: 6px;
    padding: 6px 0 4px;
  }
  .choices {
    width: min(300px, calc(100vw - 48px));
  }
</style>
