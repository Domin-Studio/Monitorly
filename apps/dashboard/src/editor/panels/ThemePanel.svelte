<script lang="ts">
  import { Form, required } from "../../lib/form.svelte";
  import {
    Button,
    Callout,
    ColorInput,
    Dialog,
    Field,
    Icon,
    Input,
    Segmented,
    Select,
    toast,
  } from "../../ui";
  import BackgroundEditor from "../controls/BackgroundEditor.svelte";
  import NumberField from "../controls/NumberField.svelte";
  import { contrastIssues, visiblePalettes } from "../model/color";
  import { FONTS, PALETTES, PALETTE_LABELS, matchPreset } from "../model/presets";
  import type { FontStack, Palette, Theme } from "../model/types";
  import { useEditor } from "../store.svelte";

  const store = useEditor();
  const theme = $derived(store.layout.theme);
  const preset = $derived(matchPreset(theme.colors, theme.colors_dark));
  const visible = $derived(visiblePalettes(theme));
  const which = $derived(store.shownScheme === "dark" ? "colors_dark" : "colors");
  const palette = $derived(theme[which]);
  const issues = $derived(contrastIssues(palette));
  /** The palette that is not on screen can have problems too. */
  const otherIssues = $derived(
    visible.length === 2 ? contrastIssues(theme[which === "colors" ? "colors_dark" : "colors"]).length : 0,
  );
  /** Written by hand or by the server, the entries can be in any order. */
  const key = (t: Theme) => JSON.stringify(Object.entries(t).sort(([a], [b]) => a.localeCompare(b)));
  const current = $derived(key(theme));
  let saving = $state(false);
  let name = $state("");
  const form = new Form();
  function startSaving() {
    name = "";
    form.errors = {};
    saving = true;
  }
  async function save() {
    const done = await form.submit(() => store.saveTheme(name.trim()), {
      name: required(name, "Enter a name."),
    });
    if (!done) return;
    saving = false;
    toast.success(`“${name.trim()}” can now be used on other pages and in the dashboard.`);
  }

  const fonts = FONTS.map((f) => ({ value: f.id, label: f.name }));
  const stackOf = (id: FontStack) => FONTS.find((f) => f.id === id)?.stack;

  const COLOURS: { title: string; keys: (keyof Palette)[] }[] = [
    { title: "Page", keys: ["background", "surface", "text", "muted", "border", "accent"] },
    { title: "Status", keys: ["up", "degraded", "down", "maintenance"] },
  ];
</script>

<div class="panel-body">
  <Field
    label="Mode"
    group
    help={theme.mode === "auto" ? "Follows each visitor’s system setting." : undefined}
  >
    <Segmented
      label="Mode"
      size="sm"
      full
      options={[
        { value: "light", label: "Light", icon: "sun" },
        { value: "dark", label: "Dark", icon: "moon" },
        { value: "auto", label: "Automatic" },
      ]}
      bind:value={() => theme.mode, (mode) => mode && store.theme({ mode })}
    />
  </Field>

  {#snippet swatches(light: Palette, dark: Palette)}
    <span class="chips" aria-hidden="true">
      {#each [light, dark] as side, i (i)}
        <span style:background={side.background} style:color={side.text}>
          <i style:background={side.accent}></i>Aa
        </span>
      {/each}
    </span>
  {/snippet}

  <Field label="Your themes" group>
    {#if store.themes.length}
      <ul class="presets">
        {#each store.themes as t (t.id)}
          <li>
            <button
              type="button"
              aria-pressed={key(t.theme) === current}
              onclick={() => store.theme($state.snapshot(t.theme) as Theme, "preset")}
            >
              {@render swatches(t.theme.colors, t.theme.colors_dark)}
              <span class="preset-name">
                <span class="truncate">{t.name}</span>{#if key(t.theme) === current}<Icon name="check" />{/if}
              </span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <div>
      <Button size="sm" onclick={startSaving}>Save as theme</Button>
    </div>
  </Field>

  <Field label="Palette" group>
    <ul class="presets">
      {#each PALETTES as p (p.id)}
        <li>
          <button
            type="button"
            aria-pressed={preset?.id === p.id}
            onclick={() => store.theme({ colors: { ...p.light }, colors_dark: { ...p.dark } }, "preset")}
          >
            {@render swatches(p.light, p.dark)}
            <span class="preset-name">
              {p.name}{#if preset?.id === p.id}<Icon name="check" />{/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  </Field>

  <section>
    <div class="heading">
      <h3>Colours</h3>
      {#if theme.mode === "auto"}
        <Segmented
          label="Palette to edit"
          size="sm"
          options={[
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
          bind:value={() => store.scheme, (v) => v && (store.scheme = v)}
        />
      {/if}
    </div>
    {#if issues.length}
      <Callout tone="warning" title="Too little contrast">
        <ul class="issues">
          {#each issues as issue (issue.key)}<li>{issue.message}</li>{/each}
        </ul>
        <p class="small">
          Until you change them, the page shows a stronger shade so that everyone can read it.
        </p>
      </Callout>
    {/if}
    {#if otherIssues}
      <p class="small muted">
        The {store.shownScheme === "dark" ? "light" : "dark"} palette also has contrast warnings.
      </p>
    {/if}
    {#each COLOURS as group (group.title)}
      <div class="colours">
        <h4>{group.title}</h4>
        {#each group.keys as key (key)}
          <div class={["colour", issues.some((i) => i.key === key) && "warn"]}>
            <span>{PALETTE_LABELS[key]}</span>
            <ColorInput
              label={PALETTE_LABELS[key]}
              value={palette[key]}
              onchange={(value) => store.theme({ [which]: { ...palette, [key]: value } }, `${which}.${key}`)}
            />
          </div>
        {/each}
      </div>
    {/each}
  </section>

  <section>
    <h3>Typography</h3>
    <Field label="Headings">
      <Select
        options={fonts}
        value={theme.font_heading}
        onchange={(font_heading) => store.theme({ font_heading })}
      />
    </Field>
    <Field label="Body text" help="All fonts are already on visitors’ devices, so nothing is downloaded.">
      <Select options={fonts} value={theme.font_body} onchange={(font_body) => store.theme({ font_body })} />
    </Field>
    <p class="sample" aria-hidden="true">
      <strong style:font-family={stackOf(theme.font_heading)}>All systems operational</strong>
      <span style:font-family={stackOf(theme.font_body)}>Checked a moment ago from three locations.</span>
    </p>
    <NumberField
      label="Text size"
      min={14}
      max={20}
      value={theme.font_size}
      onchange={(font_size) => store.theme({ font_size })}
    />
  </section>

  <section>
    <h3>Shape</h3>
    <NumberField
      label="Page width"
      min={640}
      max={1280}
      step={20}
      value={theme.width}
      onchange={(width) => store.theme({ width })}
    />
    <NumberField
      label="Corner radius"
      min={0}
      max={24}
      value={theme.radius}
      onchange={(radius) => store.theme({ radius })}
    />
    <Field label="Cards" group>
      <Segmented
        label="Cards"
        size="sm"
        full
        options={[
          { value: "flat", label: "Flat" },
          { value: "outlined", label: "Outlined" },
          { value: "raised", label: "Raised" },
        ]}
        bind:value={
          () => theme.surface_style, (surface_style) => surface_style && store.theme({ surface_style })
        }
      />
    </Field>
  </section>

  <section>
    <h3>Page background</h3>
    <BackgroundEditor
      label="Fill"
      noneLabel="Palette"
      {palette}
      value={theme.background}
      onchange={(background) => store.theme({ background })}
    />
  </section>
</div>

<Dialog bind:open={saving} size="sm" title="Save as theme" onsubmit={save}>
  <Field label="Name" error={form.errors.name} help="Keeps the colours, fonts, corners and background.">
    <Input bind:value={name} maxlength={80} placeholder="Company colours" autofocus />
  </Field>
  {#snippet footer()}
    <Button onclick={() => (saving = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>Save theme</Button>
  {/snippet}
</Dialog>

<style>
  .panel-body {
    display: grid;
    gap: var(--sp-5);
    padding: var(--sp-4);
  }
  section {
    display: grid;
    gap: var(--sp-3);
    padding-top: var(--sp-4);
    border-top: 1px solid var(--border);
  }
  .heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .presets {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-2);
  }
  .presets button {
    display: grid;
    width: 100%;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
    cursor: pointer;
  }
  .presets button:hover {
    border-color: var(--text-3);
  }
  .presets button[aria-pressed="true"] {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .chips {
    display: grid;
    grid-template-columns: 1fr 1fr;
    height: 40px;
    border-bottom: 1px solid var(--border);
  }
  .chips span {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .chips i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
  }
  .preset-name {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    padding: 0 8px;
    font-size: var(--fs-xs);
    font-weight: 550;
  }
  .truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .preset-name :global(svg) {
    color: var(--accent-text);
  }
  h4 {
    font-size: var(--fs-xs);
    color: var(--text-2);
  }
  .colours {
    display: grid;
    gap: 6px;
  }
  .colour {
    display: grid;
    grid-template-columns: 1fr 132px;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-sm);
  }
  .colour :global {
    .swatch {
      width: 28px;
      height: 28px;
    }
    .hex {
      height: 28px;
      padding: 0 8px;
      font-size: var(--fs-xs);
    }
  }
  .warn > span {
    color: var(--degraded);
    font-weight: 600;
  }
  .issues {
    display: grid;
    gap: 4px;
    font-size: var(--fs-sm);
  }
  .sample {
    display: grid;
    gap: 2px;
    padding: var(--sp-3);
    border-radius: var(--radius);
    background: var(--surface-2);
  }
  .sample strong {
    font-size: var(--fs-lg);
  }
  .sample span {
    font-size: var(--fs-sm);
  }
</style>
