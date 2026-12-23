<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    href?: string;
    actions?: Snippet;
    children: Snippet;
  }
  let { title, href, actions, children }: Props = $props();
  const id = $props.id();
</script>

<section aria-labelledby={id}>
  <header>
    <h2 {id}>
      {#if href}<a {href}>{title}</a>{:else}{title}{/if}
    </h2>
    {@render actions?.()}
  </header>
  <div class="body">{@render children()}</div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--sp-2);
    min-height: 44px;
    padding: 0 var(--sp-4);
  }
  h2 {
    font-size: var(--fs-md);
  }
  h2 a {
    color: inherit;
  }
  .body {
    flex: 1;
    min-width: 0;
    padding: 0 var(--sp-4) var(--sp-4);
  }
</style>
