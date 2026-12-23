<script lang="ts" generics="T extends string | number | null">
  import type { HTMLSelectAttributes } from "svelte/elements";
  import { getField } from "./field";
  import Icon from "./Icon.svelte";

  interface Option {
    value: T;
    label: string;
    disabled?: boolean;
    /** Consecutive options with the same group render inside an optgroup. */
    group?: string;
  }
  type Props = {
    value?: T;
    options: readonly Option[];
    size?: "sm" | "md";
    onchange?: (value: T) => void;
  } & Omit<HTMLSelectAttributes, "value" | "onchange" | "size">;

  let {
    value = $bindable(),
    options,
    size = "md",
    onchange,
    class: className = "",
    ...rest
  }: Props = $props();
  const field = getField();
  const groups = $derived.by(() => {
    const out: { name?: string; options: Option[] }[] = [];
    for (const option of options) {
      const last = out.at(-1);
      if (last && last.name === option.group) last.options.push(option);
      else out.push({ name: option.group, options: [option] });
    }
    return out;
  });
</script>

{#snippet list(items: Option[])}
  {#each items as option (option.value)}
    <option value={option.value} disabled={option.disabled}>{option.label}</option>
  {/each}
{/snippet}

<div class={["wrap", size, className]}>
  <select
    id={field?.id}
    aria-describedby={field?.describedBy}
    aria-invalid={field?.invalid || undefined}
    class="ui-control"
    {...rest}
    bind:value
    onchange={() => onchange?.(value as T)}
  >
    {#each groups as group, i (i)}
      {#if group.name}
        <optgroup label={group.name}>{@render list(group.options)}</optgroup>
      {:else}
        {@render list(group.options)}
      {/if}
    {/each}
  </select>
  <span class="chevron"><Icon name="chevron-down" /></span>
</div>

<style>
  .wrap {
    position: relative;
    min-width: 0;
    width: 100%;
  }
  select {
    appearance: none;
    padding-right: 30px;
    text-overflow: ellipsis;
    cursor: pointer;
  }
  .sm select {
    height: 28px;
    font-size: var(--fs-sm);
  }
  .chevron {
    position: absolute;
    right: 8px;
    top: 0;
    bottom: 0;
    display: grid;
    place-items: center;
    color: var(--text-3);
    pointer-events: none;
  }
  option,
  optgroup {
    background: var(--surface);
    color: var(--text);
  }
</style>
