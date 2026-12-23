<script lang="ts">
  import { Button, Callout, Checkbox, Field, Input, Segmented, Select, Switch, Textarea } from "../../ui";
  import ImagePicker from "../controls/ImagePicker.svelte";
  import LinksEditor from "../controls/LinksEditor.svelte";
  import ListEditor from "../controls/ListEditor.svelte";
  import MonitorPicker from "../controls/MonitorPicker.svelte";
  import NumberField from "../controls/NumberField.svelte";
  import { NETWORKS } from "../model/catalog";
  import { completeLink, linkProblem } from "../model/links";
  import type { Block, MonitorRef, ServiceGroup, SocialNetwork } from "../model/types";
  import { useEditor } from "../store.svelte";

  let { block }: { block: Block } = $props();
  const store = useEditor();
  const set = (patch: object) => store.props(block.id, patch);

  const DAYS = [7, 14, 30, 60, 90, 180, 365].map((n) => ({ value: n, label: `${n} days` }));
  const PERIODS = [
    [1, "24 hours"],
    [7, "7 days"],
    [30, "30 days"],
    [90, "90 days"],
    [365, "365 days"],
  ] as const;
  const daysOf = (value: number) =>
    DAYS.some((d) => d.value === value) ? DAYS : [...DAYS, { value, label: `${value} days` }];
  const refs = (ids: string[]): MonitorRef[] => ids.map((id) => ({ id, label: "", description: "" }));
  const providerOf = (id: string) => store.providers.find((p) => p.id === id)?.name ?? id;
</script>

{#snippet title(value: string, placeholder = "")}
  <Field label="Title" optional>
    <Input {placeholder} bind:value={() => value, (v) => set({ title: v })} />
  </Field>
{/snippet}
{#snippet text(label: string, key: string, value: string, placeholder = "")}
  <Field {label} optional>
    <Input {placeholder} bind:value={() => value, (v) => set({ [key]: v })} />
  </Field>
{/snippet}
{#snippet address(label: string, key: string, value: string, optional: boolean, help?: string)}
  <Field {label} {optional} {help} error={linkProblem(value) ?? undefined}>
    <Input
      type="url"
      placeholder="https://"
      bind:value={() => value, (v) => set({ [key]: v })}
      onblur={() => completeLink(value) !== value && set({ [key]: completeLink(value) })}
    />
  </Field>
{/snippet}

{#if block.type === "header"}
  {const p = $derived(block.props)}
  <ImagePicker label="Logo" value={p.logo} onchange={(logo) => set({ logo })} />
  {#if p.logo}
    <ImagePicker
      label="Logo for dark mode"
      help="Used on dark backgrounds. Without one, the same logo is shown."
      value={p.logo_dark}
      onchange={(logo_dark) => set({ logo_dark })}
    />
    <NumberField
      label="Logo height"
      min={16}
      max={160}
      value={p.logo_height}
      onchange={(logo_height) => set({ logo_height })}
    />
  {/if}
  {@render title(p.title, store.page.name)}
  <LinksEditor label="Navigation links" links={p.links} onchange={(links) => set({ links })} />
  <Switch
    label="Subscribe button"
    checked={p.show_subscribe}
    onchange={(show_subscribe) => set({ show_subscribe })}
  />
{:else if block.type === "overall_status"}
  {const p = $derived(block.props)}
  <Field label="Appearance" group>
    <Segmented
      label="Appearance"
      size="sm"
      full
      options={[
        { value: "banner", label: "Banner" },
        { value: "card", label: "Card" },
        { value: "text", label: "Text" },
      ]}
      bind:value={() => p.variant, (variant) => variant && set({ variant })}
    />
  </Field>
  <Switch
    label="Show when it was updated"
    checked={p.show_updated}
    onchange={(show_updated) => set({ show_updated })}
  />
  <Field label="Your own wording" group help="Empty fields use the built-in text in the page’s language.">
    <div class="wording">
      <Input
        id={undefined}
        aria-label="When everything works"
        placeholder="When everything works"
        bind:value={() => p.text_up, (text_up) => set({ text_up })}
      />
      <Input
        id={undefined}
        aria-label="When something is degraded"
        placeholder="When something is degraded"
        bind:value={() => p.text_degraded, (text_degraded) => set({ text_degraded })}
      />
      <Input
        id={undefined}
        aria-label="When something is down"
        placeholder="When something is down"
        bind:value={() => p.text_down, (text_down) => set({ text_down })}
      />
      <Input
        id={undefined}
        aria-label="During maintenance"
        placeholder="During maintenance"
        bind:value={() => p.text_maintenance, (text_maintenance) => set({ text_maintenance })}
      />
    </div>
  </Field>
{:else if block.type === "monitor_list"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <MonitorPicker details label="Monitors" monitors={p.monitors} onchange={(monitors) => set({ monitors })} />
  <Switch label="Uptime bars" checked={p.show_bars} onchange={(show_bars) => set({ show_bars })} />
  {#if p.show_bars}
    <Field label="Period of the bars">
      <Select options={daysOf(p.days)} value={p.days} onchange={(days) => set({ days })} />
    </Field>
  {/if}
  <Switch
    label="Uptime percentage"
    checked={p.show_uptime}
    onchange={(show_uptime) => set({ show_uptime })}
  />
  <Switch
    label="Current response time"
    checked={p.show_latency}
    onchange={(show_latency) => set({ show_latency })}
  />
  <Field label="Density" group>
    <Segmented
      label="Density"
      size="sm"
      full
      options={[
        { value: "comfortable", label: "Comfortable" },
        { value: "compact", label: "Compact" },
      ]}
      bind:value={() => p.density, (density) => density && set({ density })}
    />
  </Field>
{:else if block.type === "service_groups"}
  {const p = $derived(block.props)}
  <Field label="Groups" group>
    <div class="groups">
      <ListEditor
        items={p.groups}
        name={(g: ServiceGroup, i) => g.name || `group ${i + 1}`}
        empty="No groups yet."
        onchange={(groups) => set({ groups })}
      >
        {#snippet item(group, i, patch)}
          <div class="group">
            <Input
              id={undefined}
              aria-label="Name of group {i + 1}"
              placeholder="Group name"
              bind:value={() => group.name, (name) => patch({ name: String(name) })}
            />
            <MonitorPicker
              details
              label="Monitors in this group"
              monitors={group.monitors}
              onchange={(monitors) => patch({ monitors })}
            />
            <Checkbox
              label="Start collapsed"
              checked={group.collapsed}
              onchange={(collapsed) => patch({ collapsed })}
            />
          </div>
        {/snippet}
      </ListEditor>
      <Button
        size="sm"
        icon="plus"
        onclick={() =>
          set({
            groups: [...p.groups, { name: `Group ${p.groups.length + 1}`, monitors: [], collapsed: false }],
          })}
      >
        Add group
      </Button>
    </div>
  </Field>
  <Switch label="Uptime bars" checked={p.show_bars} onchange={(show_bars) => set({ show_bars })} />
  {#if p.show_bars}
    <Field label="Period of the bars">
      <Select options={daysOf(p.days)} value={p.days} onchange={(days) => set({ days })} />
    </Field>
  {/if}
{:else if block.type === "uptime_stats"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <Field label="Periods" group>
    <div class="periods">
      {#each PERIODS as [days, label] (days)}
        <Checkbox
          {label}
          checked={p.periods.includes(days)}
          disabled={p.periods.length === 1 && p.periods[0] === days}
          onchange={(on) =>
            set({
              periods: PERIODS.map(([d]) => d).filter((d) => (d === days ? on : p.periods.includes(d))),
            })}
        />
      {/each}
    </div>
  </Field>
  <MonitorPicker
    label="Monitors"
    empty="Covers every monitor on this page."
    monitors={refs(p.monitors)}
    onchange={(monitors) => set({ monitors: monitors.map((m) => m.id) })}
  />
{:else if block.type === "response_chart"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <MonitorPicker
    label="Monitors"
    max={6}
    help="Up to six, so that the lines can be told apart."
    monitors={refs(p.monitors)}
    onchange={(monitors) => set({ monitors: monitors.map((m) => m.id) })}
  />
  <Field label="Period" group>
    <Segmented
      label="Period"
      size="sm"
      full
      options={[
        { value: 24, label: "24 hours" },
        { value: 168, label: "7 days" },
        { value: 720, label: "30 days" },
      ]}
      bind:value={() => p.hours, (hours) => hours && set({ hours })}
    />
  </Field>
  <NumberField
    label="Height"
    min={80}
    max={600}
    step={10}
    value={p.height}
    onchange={(height) => set({ height })}
  />
{:else if block.type === "active_incidents"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <Switch
    label="Show when there are none"
    help="Otherwise the block disappears while everything works."
    checked={p.show_empty}
    onchange={(show_empty) => set({ show_empty })}
  />
{:else if block.type === "incident_history"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <NumberField
    label="Days to show"
    unit=""
    min={1}
    max={90}
    value={p.days}
    onchange={(days) => set({ days })}
  />
  <Switch
    label="List days without incidents"
    checked={p.show_empty_days}
    onchange={(show_empty_days) => set({ show_empty_days })}
  />
{:else if block.type === "maintenance"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <Switch
    label="Show when none is planned"
    checked={p.show_empty}
    onchange={(show_empty) => set({ show_empty })}
  />
  <Switch
    label="Include completed maintenance"
    checked={p.show_completed}
    onchange={(show_completed) => set({ show_completed })}
  />
{:else if block.type === "provider_announcements"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <Field label="Providers" group>
    <div class="groups">
      <ListEditor
        items={p.providers}
        name={(id: string) => providerOf(id)}
        empty="No providers chosen yet."
        onchange={(providers) => set({ providers })}
      >
        {#snippet item(id)}<span class="provider truncate">{providerOf(id)}</span>{/snippet}
      </ListEditor>
      <Select
        aria-label="Add a provider"
        options={[
          { value: "", label: "Add a provider" },
          ...store.providers
            .filter((v) => !p.providers.includes(v.id))
            .map((v) => ({ value: v.id, label: v.name })),
        ]}
        value=""
        onchange={(id) => id && set({ providers: [...p.providers, id] })}
      />
    </div>
  </Field>
  <NumberField
    label="Announcements to show"
    unit=""
    min={1}
    max={20}
    value={p.limit}
    onchange={(limit) => set({ limit })}
  />
{:else if block.type === "text"}
  {const p = $derived(block.props)}
  <Field label="Text" help="Markdown: **bold**, *italic*, [link](https://…), - list, ## heading.">
    <Textarea mono rows={10} bind:value={() => p.markdown, (markdown) => set({ markdown: markdown ?? "" })} />
  </Field>
  <Button size="sm" icon="edit" onclick={() => (store.editing = block.id)}>Edit on the page</Button>
{:else if block.type === "heading"}
  {const p = $derived(block.props)}
  <Field label="Text">
    <Input maxlength={200} bind:value={() => p.text, (text) => set({ text })} />
  </Field>
  <Field label="Level" group help="Use levels in order: they tell screen readers how the page is organised.">
    <Segmented
      label="Level"
      size="sm"
      full
      options={[1, 2, 3, 4].map((n) => ({ value: n, label: `H${n}` }))}
      bind:value={() => p.level, (level) => level && set({ level })}
    />
  </Field>
{:else if block.type === "image"}
  {const p = $derived(block.props)}
  <ImagePicker label="Picture" value={p.url} onchange={(url) => set({ url })} />
  <Field
    label="Description"
    help="Read out by screen readers. Leave empty if the picture is only decoration."
  >
    <Input maxlength={300} bind:value={() => p.alt, (alt) => set({ alt })} />
  </Field>
  <NumberField
    label="Width"
    unit="%"
    min={10}
    max={100}
    value={p.width}
    onchange={(width) => set({ width })}
  />
  {@render address("Link", "link", p.link, true)}
{:else if block.type === "button"}
  {const p = $derived(block.props)}
  <Field label="Label"><Input maxlength={80} bind:value={() => p.label, (label) => set({ label })} /></Field>
  {@render address(
    "Address",
    "url",
    p.url,
    false,
    p.url ? undefined : "Visitors go here when they press the button.",
  )}
  <Field label="Appearance" group>
    <Segmented
      label="Appearance"
      size="sm"
      full
      options={[
        { value: "solid", label: "Solid" },
        { value: "outline", label: "Outline" },
        { value: "link", label: "Link" },
      ]}
      bind:value={() => p.variant, (variant) => variant && set({ variant })}
    />
  </Field>
{:else if block.type === "separator"}
  {const p = $derived(block.props)}
  <Field label="Appearance" group>
    <Segmented
      label="Appearance"
      size="sm"
      full
      options={[
        { value: "line", label: "Line" },
        { value: "dashed", label: "Dashed" },
        { value: "space", label: "Space only" },
      ]}
      bind:value={() => p.variant, (variant) => variant && set({ variant })}
    />
  </Field>
  <NumberField label="Height" min={0} max={200} value={p.spacing} onchange={(spacing) => set({ spacing })} />
{:else if block.type === "contact"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <Field label="Email" optional>
    <Input
      type="email"
      placeholder="support@example.com"
      bind:value={() => p.email, (email) => set({ email })}
    />
  </Field>
  {@render text("Phone", "phone", p.phone, "+44 20 7946 0000")}
  {@render address("Support page", "url", p.url, true)}
  <Field label="Note" optional>
    <Textarea rows={2} bind:value={() => p.note, (note) => set({ note: note ?? "" })} />
  </Field>
{:else if block.type === "social_links"}
  {const p = $derived(block.props)}
  <Field label="Profiles" group>
    <div class="groups">
      <ListEditor
        items={p.links}
        name={(l) => NETWORKS.find((n) => n.id === l.network)?.name ?? l.network}
        empty="No profiles yet."
        onchange={(links) => set({ links })}
      >
        {#snippet item(link, i, patch)}
          {const network = $derived(NETWORKS.find((n) => n.id === link.network))}
          <div class="group">
            <Select
              id={undefined}
              aria-label="Network of profile {i + 1}"
              options={NETWORKS.map((n) => ({ value: n.id, label: n.name }))}
              value={link.network}
              onchange={(value: SocialNetwork) => patch({ network: value })}
            />
            <Input
              id={undefined}
              type="url"
              aria-label="Address of profile {i + 1}"
              placeholder={network?.placeholder}
              aria-invalid={linkProblem(link.url) !== null || undefined}
              bind:value={() => link.url, (url) => patch({ url: String(url) })}
              onblur={() => completeLink(link.url) !== link.url && patch({ url: completeLink(link.url) })}
            />
            {#if linkProblem(link.url)}<p class="problem">{linkProblem(link.url)}</p>{/if}
          </div>
        {/snippet}
      </ListEditor>
      <Button
        size="sm"
        icon="plus"
        onclick={() => {
          const used = new Set(p.links.map((l) => l.network));
          const network = NETWORKS.find((n) => !used.has(n.id))?.id ?? "website";
          set({ links: [...p.links, { network, url: "" }] });
        }}
      >
        Add profile
      </Button>
    </div>
  </Field>
{:else if block.type === "subscribe_form"}
  {const p = $derived(block.props)}
  {@render title(p.title)}
  <Field label="Description" optional>
    <Textarea
      rows={2}
      bind:value={() => p.description, (description) => set({ description: description ?? "" })}
    />
  </Field>
  {@render text("Button label", "button", p.button)}
{:else if block.type === "footer"}
  {const p = $derived(block.props)}
  {@render text("Text", "text", p.text, `© ${new Date().getFullYear()} ${store.page.name}`)}
  <LinksEditor label="Links" links={p.links} onchange={(links) => set({ links })} />
{:else if block.type === "plugin"}
  <Callout tone="info">
    This block is supplied by the plugin <strong>{block.props.plugin_id}</strong>. Its content is set up in
    the plugin’s settings.
  </Callout>
{/if}

<style>
  .wording,
  .group {
    display: grid;
    gap: 6px;
  }
  .group {
    gap: var(--sp-3);
    padding: 2px 0 6px;
  }
  .groups {
    display: grid;
    gap: var(--sp-2);
    justify-items: start;
  }
  .groups > :global(ul),
  .groups > :global(p),
  .groups > :global(.wrap) {
    width: 100%;
  }
  .periods {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  .provider {
    display: block;
    line-height: 28px;
  }
  .problem {
    font-size: var(--fs-xs);
    color: var(--down);
  }
</style>
