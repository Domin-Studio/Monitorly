<script lang="ts">
  import { Callout, Field, Input, Select, Switch, Textarea } from "../../ui";
  import { timezones } from "../../lib/format";
  import ImagePicker from "../controls/ImagePicker.svelte";
  import { checkCss } from "../model/css";
  import { useEditor } from "../store.svelte";

  const store = useEditor();
  const s = $derived(store.layout.settings);
  let escaped = $state(false);
  const warnings = $derived(checkCss(s.custom_css));

  /** Languages with translated built-in labels; see `crates/status-pages/src/i18n.rs`. */
  const LANGUAGES = [
    ["", "English (default)"],
    ["en-GB", "English (United Kingdom)"],
    ["en-US", "English (United States)"],
    ["de", "Deutsch"],
    ["fr", "Français"],
    ["es", "Español"],
    ["it", "Italiano"],
    ["nl", "Nederlands"],
    ["pl", "Polski"],
    ["pt", "Português"],
  ].map(([value, label]) => ({ value: value!, label: label! }));
  const languages = $derived(
    LANGUAGES.some((l) => l.value === s.language)
      ? LANGUAGES
      : [...LANGUAGES, { value: s.language, label: s.language }],
  );
  const zones = [
    { value: "", label: "UTC (default)" },
    ...timezones().map((zone) => ({ value: zone, label: zone.replaceAll("_", " ") })),
  ];
  const zoneOptions = $derived(
    zones.some((z) => z.value === s.timezone) ? zones : [...zones, { value: s.timezone, label: s.timezone }],
  );
</script>

<div class="panel-body">
  <Field label="Title" help="Shown in browser tabs, search results and shared links.">
    <Input
      maxlength={120}
      placeholder={store.page.name}
      bind:value={() => s.title, (v) => store.settings({ title: String(v) })}
    />
  </Field>
  <Field label="Description" help="One or two sentences for search results and shared links.">
    <Textarea
      rows={3}
      maxlength={300}
      bind:value={() => s.description, (v) => store.settings({ description: v ?? "" })}
    />
  </Field>
  <ImagePicker
    label="Favicon"
    help="Square, at least 48 × 48 pixels."
    value={s.favicon}
    onchange={(favicon) => store.settings({ favicon })}
  />
  <ImagePicker
    label="Social image"
    help="Shown when the page is shared. 1200 × 630 pixels works everywhere."
    value={s.social_image}
    onchange={(social_image) => store.settings({ social_image })}
  />
  <section>
    <h3>Region</h3>
    <Field label="Language" help="Built-in labels and dates. Your own text is not translated.">
      <Select options={languages} value={s.language} onchange={(language) => store.settings({ language })} />
    </Field>
    <Field label="Time zone">
      <Select
        options={zoneOptions}
        value={s.timezone}
        onchange={(timezone) => store.settings({ timezone })}
      />
    </Field>
    <Switch
      label="Hide “Powered by Monitorly”"
      checked={s.hide_powered_by}
      onchange={(hide_powered_by) => store.settings({ hide_powered_by })}
    />
  </section>
  <section>
    <h3>Custom CSS</h3>
    <Field
      label="Styles"
      hideLabel
      help="Applies to this page only. Unsafe rules are removed when the page is rendered."
    >
      <Textarea
        mono
        rows={8}
        placeholder={".page h1 {\n  letter-spacing: -0.02em;\n}"}
        bind:value={() => s.custom_css, (v) => store.settings({ custom_css: v ?? "" })}
        onkeydown={(event) => {
          // Two spaces instead of a tab; Escape then Tab still leaves the field.
          if (event.key !== "Tab" || event.shiftKey || escaped) return;
          event.preventDefault();
          event.currentTarget.setRangeText(
            "  ",
            event.currentTarget.selectionStart,
            event.currentTarget.selectionEnd,
            "end",
          );
          store.settings({ custom_css: event.currentTarget.value });
        }}
        onkeyup={(event) => (escaped = event.key === "Escape" || (escaped && event.key === "Tab"))}
      />
    </Field>
    {#if warnings.length}
      <Callout tone="warning" title="Some rules will not be used">
        <ul class="warnings">
          {#each warnings.slice(0, 8) as w, i (i)}<li>
              <span class="num">Line {w.line}:</span>
              {w.message}
            </li>{/each}
        </ul>
        {#if warnings.length > 8}<p class="small">And {warnings.length - 8} more.</p>{/if}
      </Callout>
    {/if}
  </section>
</div>

<style>
  .panel-body {
    display: grid;
    gap: var(--sp-4);
    padding: var(--sp-4);
  }
  section {
    display: grid;
    gap: var(--sp-3);
    padding-top: var(--sp-4);
    border-top: 1px solid var(--border);
  }
  .warnings {
    display: grid;
    gap: 4px;
    font-size: var(--fs-sm);
  }
</style>
