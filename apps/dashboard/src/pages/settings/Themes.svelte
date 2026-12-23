<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import ThemePreview from "../../components/ThemePreview.svelte";
  import { contrastIssues } from "../../editor/model/color";
  import { FONTS, PALETTE_LABELS } from "../../editor/model/presets";
  import { defaultTheme } from "../../editor/model/schema";
  import type { Palette, Theme } from "../../editor/model/types";
  import { all, api } from "../../lib/api";
  import { parseThemeFile, PRESETS, themeFile } from "../../lib/colours";
  import { Form, required } from "../../lib/form.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import { theme as appearance } from "../../lib/theme.svelte";
  import type { Organisation, SavedTheme } from "../../lib/types";
  import {
    Badge,
    Button,
    Callout,
    ColorInput,
    confirm,
    Dialog,
    EmptyState,
    Field,
    Input,
    Menu,
    Segmented,
    Select,
    toast,
    type MenuItem,
  } from "../../ui";

  const base = `${session.base}/themes`;
  const list = new Resource(() => all<SavedTheme>(base), { collections: ["themes"] });
  const canWrite = $derived(session.can("status_pages:write"));
  const standard = $derived(session.org?.settings.dashboard_theme ?? "");

  let editing = $state<string | "new">();
  let name = $state("");
  let draft = $state<Theme>(defaultTheme());
  let side = $state<"colors" | "colors_dark">("colors");
  let start = $state("");
  let file = $state<HTMLInputElement>();
  const form = new Form();
  const issues = $derived(contrastIssues(draft[side]));
  const otherIssues = $derived(contrastIssues(draft[side === "colors" ? "colors_dark" : "colors"]).length);

  const GROUPS: { title: string; keys: (keyof Palette)[] }[] = [
    { title: "Page", keys: ["background", "surface", "text", "muted", "border", "accent"] },
    { title: "Status", keys: ["up", "degraded", "down", "maintenance"] },
  ];

  function edit(target: "new" | string, title: string, theme: Theme) {
    editing = target;
    name = title;
    draft = structuredClone($state.snapshot(theme)) as Theme;
    side = appearance.dark ? "colors_dark" : "colors";
    start = "";
    form.errors = {};
  }
  function begin(choice: string) {
    start = choice;
    const from = PRESETS.find((p) => p.choice === choice)?.theme ?? defaultTheme();
    draft.colors = { ...from.colors };
    draft.colors_dark = { ...from.colors_dark };
  }
  async function save() {
    const body = { name: name.trim(), theme: $state.snapshot(draft) };
    const done = await form.submit(
      () => (editing === "new" ? api.post(base, body) : api.patch(`${base}/${editing}`, body)),
      { name: required(name, "Enter a name.") },
    );
    if (!done) return;
    editing = undefined;
    void list.refetch();
    void appearance.reload();
  }
  async function read(event: Event & { currentTarget: HTMLInputElement }) {
    const chosen = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!chosen) return;
    try {
      if (chosen.size > 100_000) throw new Error("This file is too large for a theme.");
      const created = await api.post<SavedTheme>(base, parseThemeFile(await chosen.text()));
      toast.success(`“${created.name}” was imported.`);
      void list.refetch();
      void appearance.reload();
    } catch (error) {
      toast.error(error);
    }
  }
  function download(t: SavedTheme) {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([themeFile(t.name, t.theme)], { type: "application/json" }));
    link.download = `${t.name.toLowerCase().replace(/[^a-z0-9]+/g, "-") || "theme"}.json`;
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
  }
  async function makeDefault(choice: string) {
    try {
      const settings = { dashboard_theme: choice };
      session.updateOrg(await api.patch<Organisation>(session.base, { settings }));
      toast.success("Everyone who has not chosen other colours now sees this theme.");
    } catch (error) {
      toast.error(error);
    }
  }
  async function remove(t: SavedTheme) {
    const ok = await confirm({
      title: `Delete “${t.name}”?`,
      message: "Status pages that use it keep their colours. Dashboards go back to the default.",
      confirmLabel: "Delete theme",
      danger: true,
    });
    if (!ok) return;
    await api.delete(`${base}/${t.id}`).catch(toast.error);
    void list.refetch();
    void appearance.reload();
  }
  const menu = (t: SavedTheme): MenuItem[] => [
    { label: "Use in this browser", onselect: () => appearance.setColours(t.id) },
    ...(session.can("org:write")
      ? [
          standard === t.id
            ? { label: "Stop using as default", onselect: () => void makeDefault("") }
            : { label: "Use as default for everyone", onselect: () => void makeDefault(t.id) },
        ]
      : []),
    { label: "Export", icon: "download", onselect: () => download(t) },
    ...(canWrite
      ? [
          "separator" as const,
          { label: "Edit", icon: "edit" as const, onselect: () => edit(t.id, t.name, t.theme) },
          { label: "Duplicate", onselect: () => edit("new", `${t.name} copy`, t.theme) },
          { label: "Delete", icon: "trash" as const, danger: true, onselect: () => void remove(t) },
        ]
      : []),
  ];
  const fonts = FONTS.map((f) => ({ value: f.id, label: f.name }));
</script>

<Section
  title="Themes"
  description="Colours, corners and fonts for the dashboard and for status pages. Choose yours under Profile, or apply one to a status page in its editor."
>
  {#snippet actions()}
    {#if canWrite}
      <Button onclick={() => file?.click()}>Import</Button>
      <Button variant="primary" icon="plus" onclick={() => edit("new", "", defaultTheme())}>New theme</Button>
    {/if}
  {/snippet}
  <input
    bind:this={file}
    type="file"
    accept=".json,application/json"
    hidden
    aria-label="Theme file"
    onchange={read}
  />
  <Loadable source={list} what="themes" rows={3}>
    {#snippet children(themes)}
      {#if themes.length}
        <ul class="grid">
          {#each themes as t (t.id)}
            <li>
              <ThemePreview theme={t.theme} dark={appearance.dark} compact />
              <div class="foot">
                <span class="name">{t.name}</span>
                {#if standard === t.id}<Badge>Default</Badge>{/if}
                {#if appearance.colours === t.id}<Badge>This browser</Badge>{/if}
                <span class="grow"></span>
                <Menu label="Actions for {t.name}" items={menu(t)} />
              </div>
            </li>
          {/each}
        </ul>
      {:else}
        <EmptyState
          compact
          title="No themes of your own yet"
          text="Create one with the colours of your company, or import a file. The palettes that ship with Monitorly are always available."
        />
      {/if}
    {/snippet}
  </Loadable>
</Section>

<Dialog
  open={editing !== undefined}
  title={editing === "new" ? "New theme" : "Edit theme"}
  size="lg"
  onsubmit={save}
  onclose={() => (editing = undefined)}
>
  {#if editing}
    <div class="editor">
      <div class="stack">
        <Field label="Name" error={form.errors.name}>
          <Input bind:value={name} placeholder="Company colours" maxlength={80} autofocus />
        </Field>
        {#if editing === "new"}
          <Field label="Start from">
            <Select
              value={start}
              onchange={begin}
              options={[
                { value: "", label: "Standard" },
                ...PRESETS.map((p) => ({ value: p.choice, label: p.name })),
              ]}
            />
          </Field>
        {/if}
        <Segmented
          label="Palette to edit"
          bind:value={side}
          options={[
            { value: "colors", label: "Light", icon: "sun" },
            { value: "colors_dark", label: "Dark", icon: "moon" },
          ]}
        />
        {#each GROUPS as group (group.title)}
          <div class="colours">
            <h3>{group.title}</h3>
            {#each group.keys as key (key)}
              <div class="colour">
                <span>{PALETTE_LABELS[key]}</span>
                <ColorInput
                  label={PALETTE_LABELS[key]}
                  value={draft[side][key]}
                  onchange={(value) => (draft[side][key] = value)}
                />
              </div>
            {/each}
          </div>
        {/each}
      </div>
      <div class="stack">
        <ThemePreview theme={draft} dark={side === "colors_dark"} />
        {#if issues.length}
          <Callout tone="warning" title="Too little contrast">
            <ul class="small">
              {#each issues as issue (issue.key)}<li>{issue.message}</li>{/each}
            </ul>
            <p class="small">A stronger shade is shown instead, so that everyone can read it.</p>
          </Callout>
        {/if}
        {#if otherIssues}<p class="small muted">
            The {side === "colors" ? "dark" : "light"} palette has contrast warnings too.
          </p>{/if}
        <Field label="Headings">
          <Select bind:value={draft.font_heading} options={fonts} />
        </Field>
        <Field label="Body text" help="With “System”, the dashboard keeps its own font.">
          <Select bind:value={draft.font_body} options={fonts} />
        </Field>
        <Field label="Corner radius" help="0 to 24 pixels. The dashboard uses 14 at most.">
          <Input
            type="number"
            min={0}
            max={24}
            bind:value={
              () => String(draft.radius),
              (v) => (draft.radius = Math.max(0, Math.min(24, Math.round(Number(v)) || 0)))
            }
          />
        </Field>
        {#if Object.keys(form.errors).some((k) => k !== "name")}
          <Callout tone="danger" title="The theme was not accepted">
            {Object.values(form.errors).join(" ")}
          </Callout>
        {/if}
      </div>
    </div>
  {/if}
  {#snippet footer()}
    <Button onclick={() => (editing = undefined)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>Save theme</Button>
  {/snippet}
</Dialog>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: var(--sp-4);
  }
  .grid li {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    overflow: hidden;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 6px 6px 12px;
    border-top: 1px solid var(--border);
  }
  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .editor {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-5);
    align-items: start;
  }
  .colours {
    display: grid;
    gap: 6px;
  }
  .colour {
    display: grid;
    grid-template-columns: 1fr 140px;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-sm);
  }
  @media (max-width: 720px) {
    .editor {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
