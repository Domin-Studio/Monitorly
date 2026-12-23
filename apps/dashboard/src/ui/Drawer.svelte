<script lang="ts">
  import type { ComponentProps } from "svelte";
  import Dialog from "./Dialog.svelte";

  let { open = $bindable(false), ...rest }: Omit<ComponentProps<typeof Dialog>, "side"> = $props();
</script>

<Dialog bind:open {...rest} side="right" />
