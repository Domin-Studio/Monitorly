<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    description?: string;
    actions?: Snippet;
    children: Snippet;
    /** Settings layout: explanation on the left, controls on the right. */
    split?: boolean;
  }
  let { title, description, actions, children, split = false }: Props = $props();
  const id = $props.id();
</script>

<section aria-labelledby={id} class={{ split }}>
  <header>
    <div class="grow">
      <h2 {id}>{title}</h2>
      {#if description}<p>{description}</p>{/if}
    </div>
    {#if actions}<div class="row wrap">{@render actions()}</div>{/if}
  </header>
  <div class="content">{@render children()}</div>
</section>

<style>
  section {
    min-width: 0;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--sp-2) var(--sp-4);
    margin-bottom: var(--sp-3);
  }
  h2 {
    line-height: 28px;
  }
  p {
    color: var(--text-2);
    font-size: var(--fs-sm);
    max-width: 68ch;
  }
  .content {
    min-width: 0;
  }
  .split {
    padding: var(--sp-5) 0;
    border-top: 1px solid var(--border);
  }
  .split:first-child {
    border-top: 0;
    padding-top: 0;
  }
  @media (min-width: 1000px) {
    .split {
      display: grid;
      grid-template-columns: minmax(220px, 3fr) minmax(0, 7fr);
      gap: var(--sp-7);
    }
    .split header {
      flex-direction: column;
    }
    .split .content {
      max-width: 680px;
    }
  }
</style>
