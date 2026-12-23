<script lang="ts">
  import Button from "./Button.svelte";
  import { copyText } from "./clipboard";
  import IconButton from "./IconButton.svelte";

  interface Props {
    text: string;
    /** Names what is copied, e.g. "Copy token". */
    label?: string;
    /** Shows the label instead of only an icon. */
    withText?: boolean;
    size?: "sm" | "md";
  }
  let { text, label = "Copy", withText = false, size = "sm" }: Props = $props();
  let state = $state<"idle" | "copied" | "failed">("idle");
  let timer: ReturnType<typeof setTimeout>;

  async function copy(event: MouseEvent) {
    state = (await copyText(text, event.currentTarget as Element)) ? "copied" : "failed";
    clearTimeout(timer);
    timer = setTimeout(() => (state = "idle"), 1800);
  }
  const current = $derived(state === "copied" ? "Copied" : state === "failed" ? "Copying failed" : label);
</script>

{#if withText}
  <Button {size} icon={state === "copied" ? "check" : "copy"} onclick={copy}>{current}</Button>
{:else}
  <IconButton {size} icon={state === "copied" ? "check" : "copy"} label={current} onclick={copy} />
{/if}
<span class="sr-only" role="status">{state === "idle" ? "" : current}</span>
