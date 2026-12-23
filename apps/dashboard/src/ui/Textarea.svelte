<script lang="ts">
  import type { HTMLTextareaAttributes } from "svelte/elements";
  import { getField } from "./field";

  type Props = {
    value?: string | null;
    mono?: boolean;
    element?: HTMLTextAreaElement;
  } & Omit<HTMLTextareaAttributes, "value">;

  let {
    value = $bindable(""),
    mono = false,
    rows = 4,
    element = $bindable(),
    class: className = "",
    ...rest
  }: Props = $props();
  const field = getField();
</script>

<textarea
  bind:this={element}
  id={field?.id}
  aria-describedby={field?.describedBy}
  aria-invalid={field?.invalid || undefined}
  required={field?.required || undefined}
  class={["ui-control", mono && "mono", className]}
  spellcheck={mono ? false : undefined}
  {rows}
  {...rest}
  bind:value></textarea>

<style>
  textarea {
    height: auto;
    padding: 8px 10px;
    line-height: 1.5;
    resize: vertical;
    field-sizing: content;
    min-height: calc(var(--rows, 3) * 1.5em);
    max-height: 60vh;
  }
</style>
