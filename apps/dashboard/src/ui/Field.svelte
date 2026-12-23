<script lang="ts">
  import type { Snippet } from "svelte";
  import { setField } from "./field";
  import Icon from "./Icon.svelte";

  interface Props {
    label: string;
    help?: string;
    error?: string;
    /** Marks fields that may stay empty. Everything else is assumed to be needed. */
    optional?: boolean;
    required?: boolean;
    hideLabel?: boolean;
    /** Use for groups of controls: renders a fieldset with a legend. */
    group?: boolean;
    action?: Snippet;
    children: Snippet;
  }
  let {
    label,
    help,
    error,
    optional = false,
    required = false,
    hideLabel = false,
    group = false,
    action,
    children,
  }: Props = $props();
  const id = $props.id();

  setField({
    get id() {
      return id;
    },
    get describedBy() {
      return [error && `${id}-error`, help && `${id}-help`].filter(Boolean).join(" ") || undefined;
    },
    get invalid() {
      return Boolean(error);
    },
    get required() {
      return required;
    },
  });
</script>

{#snippet text()}{label}{#if optional}{" "}<span class="optional">optional</span>{/if}{/snippet}

{#snippet messages()}
  {#if error}
    <p class="error" id="{id}-error"><Icon name="error" />{error}</p>
  {/if}
  {#if help}<p class="help" id="{id}-help">{help}</p>{/if}
{/snippet}

{#if group}
  <fieldset class="field" aria-describedby={help ? `${id}-help` : undefined}>
    <legend class={["label", hideLabel && "sr-only"]}>{@render text()}</legend>
    {@render children()}
    {@render messages()}
  </fieldset>
{:else}
  <div class="field">
    <div class={["top", hideLabel && "sr-only"]}>
      <label class="label" for={id}>{@render text()}</label>
      {@render action?.()}
    </div>
    {@render children()}
    {@render messages()}
  </div>
{/if}

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: var(--sp-2);
  }
  .label {
    font-size: var(--fs-sm);
    font-weight: 550;
    color: var(--text);
  }
  legend.label {
    margin-bottom: 6px;
  }
  .optional {
    font-weight: 400;
    color: var(--text-3);
  }
  .help {
    font-size: var(--fs-sm);
    color: var(--text-2);
    line-height: 1.45;
    max-width: 68ch;
  }
  .error {
    display: flex;
    gap: 6px;
    font-size: var(--fs-sm);
    color: var(--down);
    line-height: 1.4;
  }
  .error :global(svg) {
    margin-top: 1px;
  }
</style>
