<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    description?: string;
    parent?: { label: string; href: string };
    /** Shown behind the title, e.g. a status. */
    meta?: Snippet;
    actions?: Snippet;
  }
  let { title, description, parent, meta, actions }: Props = $props();
</script>

<svelte:head><title>{title} · Monitorly</title></svelte:head>

<header>
  <div class="grow">
    <div class="line">
      {#if parent}
        <nav aria-label="Breadcrumb">
          <a href={parent.href}>{parent.label}</a><span aria-hidden="true">/</span>
        </nav>
      {/if}
      <h1>{title}</h1>
      {@render meta?.()}
    </div>
    {#if description}<p>{description}</p>{/if}
  </div>
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
</header>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--sp-3) var(--sp-4);
    margin-bottom: var(--sp-5);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 10px;
    min-height: var(--control-h);
  }
  nav {
    display: flex;
    gap: 10px;
    font-size: var(--fs-xl);
    line-height: 1.3;
    letter-spacing: -0.015em;
  }
  nav a {
    color: var(--text-2);
  }
  nav span {
    color: var(--border-strong);
  }
  h1 {
    overflow-wrap: anywhere;
  }
  p {
    color: var(--text-2);
    max-width: 76ch;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
  }
  @media (max-width: 760px) {
    /* Grows from its content, so the actions move to their own line before the title is squeezed. */
    .grow {
      flex: 1 1 auto;
    }
    nav,
    h1 {
      font-size: 1.125rem;
    }
  }
</style>
