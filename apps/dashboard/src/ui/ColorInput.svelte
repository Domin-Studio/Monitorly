<script lang="ts">
  import { alphaOf, opaque, parseHex, withAlpha } from "./color";
  import { getField } from "./field";
  import IconButton from "./IconButton.svelte";

  interface Props {
    /** `#rrggbb`, `#rrggbbaa`, or empty when `clearable`. */
    value?: string;
    alpha?: boolean;
    /** Allows an empty value meaning "inherit"; shows a reset button. */
    clearable?: boolean;
    placeholder?: string;
    disabled?: boolean;
    /** Needed outside a Field. */
    label?: string;
    onchange?: (value: string) => void;
  }
  let {
    value = $bindable(""),
    alpha = false,
    clearable = false,
    placeholder = "Inherit",
    disabled = false,
    label,
    onchange,
  }: Props = $props();
  const field = getField();
  let draft = $state<string>();
  const invalid = $derived(draft !== undefined && draft !== "" && parseHex(draft) === null);

  function set(next: string) {
    value = next;
    onchange?.(next);
  }
  function type(text: string) {
    draft = text;
    const hex = parseHex(text);
    if (hex) set(alpha ? hex : opaque(hex));
    else if (text === "" && clearable) set("");
  }
</script>

<div class="color">
  <span class={["swatch", !value && "none"]} style:--c={value || "transparent"}>
    <input
      type="color"
      {disabled}
      aria-label="{label ?? 'Colour'}, open picker"
      value={value ? opaque(value) : "#ffffff"}
      oninput={(event) => {
        draft = undefined;
        set(withAlpha(event.currentTarget.value, alpha && value ? alphaOf(value) : 1));
      }}
    />
  </span>
  <input
    id={field?.id}
    aria-describedby={field?.describedBy}
    aria-label={field ? undefined : label}
    aria-invalid={invalid || field?.invalid || undefined}
    class="ui-control mono hex"
    {disabled}
    {placeholder}
    spellcheck="false"
    maxlength="9"
    value={draft ?? value}
    oninput={(event) => type(event.currentTarget.value)}
    onblur={() => (draft = undefined)}
  />
  {#if alpha}
    <label class="alpha">
      <span class="sr-only">Opacity in percent</span>
      <input
        class="ui-control num"
        type="number"
        min="0"
        max="100"
        disabled={disabled || !value}
        value={Math.round(alphaOf(value) * 100)}
        onchange={(event) => set(withAlpha(value, Number(event.currentTarget.value) / 100))}
      />
      <span aria-hidden="true">%</span>
    </label>
  {/if}
  {#if clearable && value}
    <IconButton
      icon="close"
      label="Reset colour"
      size="sm"
      {disabled}
      onclick={() => ((draft = undefined), set(""))}
    />
  {/if}
</div>

<style>
  .color {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .swatch {
    position: relative;
    flex: none;
    width: var(--control-h);
    height: var(--control-h);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    overflow: hidden;
    /* Checkerboard behind translucent colours. */
    background:
      linear-gradient(var(--c), var(--c)),
      repeating-conic-gradient(#c8ccd4 0 25%, #fff 0 50%) 0 0 / 10px 10px;
  }
  .swatch:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .swatch input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    opacity: 0;
    cursor: pointer;
  }
  .hex {
    min-width: 0;
    flex: 1;
  }
  .alpha {
    position: relative;
    flex: none;
    width: 62px;
  }
  .alpha input {
    padding-right: 20px;
    appearance: textfield;
  }
  .alpha input::-webkit-inner-spin-button {
    display: none;
  }
  .alpha span:last-child {
    position: absolute;
    right: 8px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--text-3);
    font-size: var(--fs-sm);
  }
</style>
