<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";
  import { getField } from "./field";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  type Props = {
    /** A number (or null when empty) for `type="number"`, otherwise a string. */
    value?: string | number | null;
    /** Unit or fixed text shown inside the control. */
    suffix?: string;
    prefix?: string;
    icon?: IconName;
    mono?: boolean;
    element?: HTMLInputElement;
  } & Omit<HTMLInputAttributes, "value" | "prefix">;

  let {
    value = $bindable(""),
    suffix,
    prefix,
    icon,
    mono = false,
    type = "text",
    element = $bindable(),
    oninput,
    class: className = "",
    ...rest
  }: Props = $props();
  const field = getField();
  let revealed = $state(false);

  function input(event: Event & { currentTarget: HTMLInputElement }) {
    const raw = event.currentTarget.value;
    value = type === "number" ? (raw === "" ? null : Number(raw)) : raw;
    oninput?.(event as Parameters<NonNullable<typeof oninput>>[0]);
  }
</script>

<div class={["wrap", className]}>
  {#if icon}<span class="icon"><Icon name={icon} /></span>{/if}
  {#if prefix}<span class="affix">{prefix}</span>{/if}
  <input
    bind:this={element}
    id={field?.id}
    aria-describedby={field?.describedBy}
    aria-invalid={field?.invalid || undefined}
    required={field?.required || undefined}
    class={[
      "ui-control",
      mono && "mono",
      icon && "has-icon",
      prefix && "after",
      (suffix || type === "password") && "before",
    ]}
    type={type === "password" && revealed ? "text" : type}
    spellcheck={mono || type === "email" || type === "url" ? false : undefined}
    {...rest}
    value={value ?? ""}
    oninput={input}
  />
  {#if type === "password"}
    <button
      type="button"
      class="affix reveal"
      aria-label={revealed ? "Hide value" : "Show value"}
      aria-pressed={revealed}
      onclick={() => (revealed = !revealed)}
    >
      <Icon name={revealed ? "eye-off" : "eye"} />
    </button>
  {:else if suffix}
    <span class="affix end">{suffix}</span>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    display: flex;
    width: 100%;
    min-width: 0;
  }
  input {
    min-width: 0;
  }
  input[type="number"] {
    font-variant-numeric: tabular-nums;
    appearance: textfield;
  }
  input::-webkit-inner-spin-button {
    display: none;
  }
  input[type="search"]::-webkit-search-cancel-button {
    display: none;
  }
  .icon {
    position: absolute;
    left: 10px;
    top: 0;
    bottom: 0;
    display: grid;
    place-items: center;
    color: var(--text-3);
    pointer-events: none;
  }
  .has-icon {
    padding-left: 32px;
  }
  .affix {
    display: grid;
    place-items: center;
    padding: 0 10px;
    border: 1px solid var(--border-strong);
    border-right: 0;
    border-radius: var(--radius) 0 0 var(--radius);
    background: var(--surface-2);
    color: var(--text-2);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .affix.end,
  .affix.reveal {
    border: 1px solid var(--border-strong);
    border-left: 0;
    border-radius: 0 var(--radius) var(--radius) 0;
  }
  .reveal {
    cursor: pointer;
  }
  .reveal:hover {
    color: var(--text);
  }
  .after {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }
  .before {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
</style>
