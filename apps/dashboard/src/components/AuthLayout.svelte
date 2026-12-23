<script lang="ts">
  import type { Snippet } from "svelte";
  import Logo from "./Logo.svelte";

  interface Props {
    title: string;
    text?: string;
    children: Snippet;
    footer?: Snippet;
    wide?: boolean;
  }
  let { title, text, children, footer, wide = false }: Props = $props();
</script>

<svelte:head><title>{title} · Monitorly</title></svelte:head>

<main class={{ wide }}>
  <Logo height={26} />
  <div class="intro">
    <h1>{title}</h1>
    {#if text}<p>{text}</p>{/if}
  </div>
  {@render children()}
  {#if footer}<footer>{@render footer()}</footer>{/if}
</main>

<style>
  main {
    display: grid;
    gap: var(--sp-5);
    max-width: 380px;
    margin: 0 auto;
    padding: max(48px, 14vh) var(--sp-4) var(--sp-6);
  }
  main > :global(*) {
    min-width: 0;
  }
  .wide {
    max-width: 640px;
    padding-top: 48px;
  }
  .intro {
    display: grid;
    gap: var(--sp-2);
    margin-top: var(--sp-3);
  }
  h1 {
    font-size: var(--fs-2xl);
    letter-spacing: -0.02em;
  }
  p {
    color: var(--text-2);
  }
  footer {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
</style>
