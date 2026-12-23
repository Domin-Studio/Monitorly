<script lang="ts">
  import type { BlockType } from "../model/types";
  import { SCHEMATICS } from "./schematics";

  let { type }: { type: BlockType } = $props();
</script>

<!-- eslint-disable-next-line svelte/no-at-html-tags -- constant drawings from schematics.ts -->
<svg viewBox="0 0 88 48" aria-hidden="true">{@html SCHEMATICS[type]}</svg>

<style>
  svg {
    display: block;
    width: 100%;
  }
  svg :global {
    .t {
      fill: var(--text-2);
    }
    .m {
      fill: var(--border-strong);
    }
    .f {
      fill: var(--surface-2);
    }
    .o {
      fill: var(--surface);
      stroke: var(--border-strong);
    }
    .a {
      fill: var(--accent);
    }
    .on {
      fill: var(--on-accent);
    }
    .u {
      fill: var(--up);
    }
    .us {
      fill: var(--up-soft);
    }
    .d {
      fill: var(--down);
    }
    .ds {
      fill: var(--down-soft);
    }
    .w {
      fill: var(--degraded);
    }
    .p {
      fill: var(--maintenance);
    }
    .l,
    .c,
    .g,
    .s {
      fill: none;
      stroke: var(--text-3);
      stroke-width: 1.5;
      stroke-linejoin: round;
      stroke-linecap: round;
    }
    .c {
      stroke: var(--accent);
      stroke-width: 1.8;
    }
    .g {
      stroke: var(--border);
      stroke-width: 1;
    }
    .s {
      stroke: var(--text-2);
    }
    .h {
      font: 650 15px var(--font);
      fill: var(--text);
    }
  }
</style>
