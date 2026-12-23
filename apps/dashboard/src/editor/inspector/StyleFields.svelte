<script lang="ts">
  import { ColorInput, Field, Icon, Segmented } from "../../ui";
  import BackgroundEditor from "../controls/BackgroundEditor.svelte";
  import NumberField from "../controls/NumberField.svelte";
  import type { BoxStyle, Device } from "../model/types";
  import { DEVICE_NAME, useEditor } from "../store.svelte";

  let { id, style, section = false }: { id: string; style: BoxStyle; section?: boolean } = $props();
  const store = useEditor();
  const palette = $derived(store.layout.theme[store.shownScheme === "dark" ? "colors_dark" : "colors"]);
  const set = (patch: Partial<BoxStyle>) => store.style(id, patch);

  const DEVICES: { id: Device; icon: "desktop" | "tablet" | "phone" }[] = [
    { id: "desktop", icon: "desktop" },
    { id: "tablet", icon: "tablet" },
    { id: "mobile", icon: "phone" },
  ];
  function toggle(device: Device) {
    const hidden = style.hide_on.includes(device);
    const next = DEVICES.map((d) => d.id).filter((d) => (d === device ? !hidden : style.hide_on.includes(d)));
    set({ hide_on: next });
    store.say(`${hidden ? "Shown" : "Hidden"} on ${DEVICE_NAME[device].toLowerCase()}`);
  }
</script>

{#if section}
  <Field label="Width" group>
    <Segmented
      label="Width"
      size="sm"
      full
      options={[
        { value: "content", label: "Page width" },
        { value: "wide", label: "Wide" },
        { value: "full", label: "Full" },
      ]}
      bind:value={() => style.width, (width) => width && set({ width })}
    />
  </Field>
{/if}
<Field label="Alignment" group>
  <Segmented
    label="Alignment"
    size="sm"
    full
    options={[
      { value: "left", label: "Left" },
      { value: "center", label: "Centre" },
      { value: "right", label: "Right" },
    ]}
    bind:value={() => style.align, (align) => align && set({ align })}
  />
</Field>
<Field label="Frame" group>
  <Segmented
    label="Frame"
    size="sm"
    full
    options={[
      { value: "none", label: "None" },
      { value: "surface", label: "Card" },
      { value: "outline", label: "Outline" },
    ]}
    bind:value={() => style.frame, (frame) => frame && set({ frame })}
  />
</Field>
<BackgroundEditor value={style.background} {palette} onchange={(background) => set({ background })} />
<Field label="Text colour" help="Leave empty to use the theme’s colour.">
  <ColorInput clearable placeholder="Theme colour" value={style.color} onchange={(color) => set({ color })} />
</Field>
<div class="spacing">
  <NumberField
    label="Padding, top and bottom"
    min={0}
    max={200}
    value={style.padding_y}
    onchange={(padding_y) => set({ padding_y })}
  />
  <NumberField
    label="Padding, sides"
    min={0}
    max={200}
    value={style.padding_x}
    onchange={(padding_x) => set({ padding_x })}
  />
  <NumberField
    label="Space below"
    min={0}
    max={200}
    value={style.margin_bottom}
    onchange={(margin_bottom) => set({ margin_bottom })}
  />
</div>
<Field label="Visible on" group>
  <div class="devices">
    {#each DEVICES as device (device.id)}
      {const visible = $derived(!style.hide_on.includes(device.id))}
      <button type="button" aria-pressed={visible} onclick={() => toggle(device.id)}>
        <Icon name={visible ? device.icon : "eye-off"} />{DEVICE_NAME[device.id]}
      </button>
    {/each}
  </div>
</Field>

<style>
  .spacing {
    display: grid;
    gap: var(--sp-3);
  }
  .devices {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 32px;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--text-3);
    font-size: var(--fs-xs);
    font-weight: 550;
    cursor: pointer;
  }
  button[aria-pressed="true"] {
    background: var(--surface);
    color: var(--text);
  }
  button[aria-pressed="false"] {
    text-decoration: line-through;
  }
  button:hover {
    border-color: var(--text-3);
  }
</style>
