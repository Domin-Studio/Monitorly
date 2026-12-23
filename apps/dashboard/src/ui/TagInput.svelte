<script lang="ts">
  import { getField } from "./field";
  import Icon from "./Icon.svelte";

  interface Props {
    values?: string[];
    placeholder?: string;
    /** Offered through the browser's autocomplete list. */
    suggestions?: readonly string[];
    mono?: boolean;
    disabled?: boolean;
    label?: string;
  }
  let {
    values = $bindable([]),
    placeholder = "",
    suggestions = [],
    mono = false,
    disabled = false,
    label,
  }: Props = $props();
  const field = getField();
  const uid = $props.id();
  let text = $state("");

  function commit() {
    const added = text
      .split(/[,\n]/)
      .map((v) => v.trim())
      .filter((v) => v && !values.includes(v));
    if (added.length) values = [...values, ...new Set(added)];
    text = "";
  }
  function key(event: KeyboardEvent) {
    if ((event.key === "Enter" && text.trim()) || event.key === ",") {
      event.preventDefault();
      commit();
    } else if (event.key === "Backspace" && !text && values.length) {
      values = values.slice(0, -1);
    }
  }
</script>

<div class={["ui-control", "tags", mono && "mono", disabled && "disabled"]}>
  {#each values as value (value)}
    <span class="tag">
      <span class="truncate">{value}</span>
      <button
        type="button"
        aria-label="Remove {value}"
        {disabled}
        onclick={() => (values = values.filter((v) => v !== value))}
      >
        <Icon name="close" />
      </button>
    </span>
  {/each}
  <input
    id={field?.id}
    aria-describedby={field?.describedBy}
    aria-label={field ? undefined : label}
    bind:value={text}
    {disabled}
    placeholder={values.length ? "" : placeholder}
    list={suggestions.length ? `${uid}-list` : undefined}
    onkeydown={key}
    onblur={commit}
  />
  {#if suggestions.length}
    <datalist id="{uid}-list">
      {#each suggestions.filter((s) => !values.includes(s)) as option (option)}<option value={option}
        ></option>{/each}
    </datalist>
  {/if}
</div>

<style>
  .tags {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    height: auto;
    min-height: var(--control-h);
    padding: 3px 4px;
  }
  .disabled {
    background: var(--surface-2);
  }
  .tag {
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    height: 26px;
    padding-left: 8px;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    font-size: var(--fs-sm);
  }
  .tag button {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-3);
    cursor: pointer;
  }
  .tag button:hover {
    color: var(--text);
  }
  .tag :global(svg) {
    width: 12px;
    height: 12px;
  }
  input {
    flex: 1;
    min-width: 90px;
    height: 26px;
    padding: 0 6px;
    border: 0;
    background: none;
    outline: none !important;
  }
</style>
