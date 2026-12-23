<script lang="ts">
  import { ColorInput, Field, Segmented, Select } from "../../ui";
  import type { Background, Palette } from "../model/types";
  import ImagePicker from "./ImagePicker.svelte";
  import NumberField from "./NumberField.svelte";

  interface Props {
    label?: string;
    value: Background;
    /** Starting colours for a new background. */
    palette: Palette;
    noneLabel?: string;
    onchange: (value: Background) => void;
  }
  let { label = "Background", value, palette, noneLabel = "None", onchange }: Props = $props();

  // Switching kinds and back keeps what was set before.
  const remembered: { [K in Background["kind"]]?: Background } = {};
  function kind(next: Background["kind"]) {
    remembered[value.kind] = value;
    const starters: Record<Background["kind"], Background> = {
      none: { kind: "none" },
      solid: { kind: "solid", color: palette.surface },
      gradient: { kind: "gradient", from: palette.surface, to: palette.background, angle: 180 },
      image: { kind: "image", url: "", fit: "cover", overlay: "" },
    };
    onchange(remembered[next] ?? starters[next]);
  }
</script>

<Field {label} group>
  <Segmented
    {label}
    size="sm"
    full
    options={[
      { value: "none", label: noneLabel },
      { value: "solid", label: "Colour" },
      { value: "gradient", label: "Gradient" },
      { value: "image", label: "Image" },
    ]}
    bind:value={() => value.kind, (v) => v && kind(v)}
  />
</Field>
{#if value.kind === "solid"}
  <ColorInput
    alpha
    label="Background colour"
    value={value.color}
    onchange={(color) => onchange({ kind: "solid", color })}
  />
{:else if value.kind === "gradient"}
  <div
    class="gradient"
    aria-hidden="true"
    style:background="linear-gradient({value.angle}deg, {value.from}, {value.to})"
  ></div>
  <Field label="From">
    <ColorInput alpha value={value.from} onchange={(from) => onchange({ ...value, from })} />
  </Field>
  <Field label="To">
    <ColorInput alpha value={value.to} onchange={(to) => onchange({ ...value, to })} />
  </Field>
  <NumberField
    label="Angle"
    unit="°"
    min={0}
    max={360}
    step={5}
    value={value.angle}
    onchange={(angle) => onchange({ ...value, angle })}
  />
{:else if value.kind === "image"}
  <ImagePicker label="Background image" value={value.url} onchange={(url) => onchange({ ...value, url })} />
  <Field label="Fit">
    <Select
      options={[
        { value: "cover", label: "Fill the area" },
        { value: "contain", label: "Show the whole image" },
        { value: "tile", label: "Repeat" },
      ]}
      value={value.fit}
      onchange={(fit) => onchange({ ...value, fit })}
    />
  </Field>
  <Field label="Colour over the image" help="A translucent colour keeps text readable.">
    <ColorInput
      alpha
      clearable
      placeholder="None"
      value={value.overlay}
      onchange={(overlay) =>
        onchange({
          ...value,
          overlay: overlay && !value.overlay && overlay.length === 7 ? `${overlay}99` : overlay,
        })}
    />
  </Field>
{/if}

<style>
  .gradient {
    height: 32px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
  }
</style>
