<script lang="ts" generics="K extends string">
  import Icon from "./Icon.svelte";

  interface Props {
    label: string;
    key: K;
    sort: { key: K; desc: boolean };
    class?: string;
  }
  let { label, key, sort = $bindable(), class: className = "" }: Props = $props();
  const active = $derived(sort.key === key);
</script>

<th class={className} aria-sort={active ? (sort.desc ? "descending" : "ascending") : undefined}>
  <button type="button" onclick={() => (sort = { key, desc: active ? !sort.desc : false })}>
    {label}
    <span class={["mark", active && "active"]}>
      <Icon name={active && sort.desc ? "arrow-down" : "arrow-up"} />
    </span>
  </button>
</th>

<style>
  button {
    position: relative;
    padding: 4px 0;
    border: 0;
    background: none;
    color: inherit;
    font-weight: 500;
    cursor: pointer;
  }
  button:hover {
    color: var(--text);
  }
  .mark {
    position: absolute;
    left: calc(100% + 1px);
    inset-block: 0;
    display: grid;
    align-items: center;
    opacity: 0;
    transform: scale(0.8);
  }
  /* Before the text in right-aligned columns, so that the header lines up with its figures. */
  .right .mark {
    left: auto;
    right: calc(100% + 1px);
  }
  button:hover .mark,
  .active {
    opacity: 1;
  }
</style>
