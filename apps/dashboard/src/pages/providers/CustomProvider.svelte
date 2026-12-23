<script lang="ts">
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { plural } from "../../lib/format";
  import { emptyMapping, formatNames } from "../../lib/providers";
  import { session } from "../../lib/session.svelte";
  import type { JsonMapping, Provider, ProviderIncident } from "../../lib/types";
  import { Button, Callout, CodeBlock, Dialog, Field, Input, Select } from "../../ui";
  import AnnouncementItem from "./AnnouncementItem.svelte";
  import MappingEditor, { type ValueRows } from "./MappingEditor.svelte";

  interface Props {
    open: boolean;
    onsaved: () => void;
  }
  let { open = $bindable(), onsaved }: Props = $props();
  let name = $state("");
  let website = $state("");
  let url = $state("");
  let format = $state<"statuspage" | "rss" | "atom" | "json" | "webhook">("statuspage");
  let mapping = $state(emptyMapping());
  let rows = $state<ValueRows>({ state_values: [], kind_values: [], impact_values: [] });
  let result = $state.raw<{ ok: boolean; message: string; items: ProviderIncident[] }>();
  let webhook = $state<string>();
  const form = new Form();
  const tester = new Form();

  const table = (key: keyof ValueRows) =>
    Object.fromEntries(rows[key].filter((r) => r.word.trim()).map((r) => [r.word.trim(), r.meaning]));
  const complete = (): JsonMapping | undefined =>
    format === "json" || format === "webhook"
      ? {
          ...$state.snapshot(mapping),
          state_values: table("state_values"),
          kind_values: table("kind_values"),
          impact_values: table("impact_values"),
        }
      : undefined;
  /** Saving and testing check the same fields. */
  const errors = $derived({ ...tester.errors, ...form.errors });
  const urlProblem = () =>
    format === "webhook" || /^https?:\/\/\S+$/.test(url.trim())
      ? undefined
      : "Enter an address that starts with https://.";

  async function test() {
    result = undefined;
    form.errors = {};
    await tester.submit(
      async () =>
        (result = await api.post(`${session.base}/providers/test`, {
          format,
          url: url.trim(),
          mapping: complete(),
        })),
      { url: urlProblem() },
    );
  }
  async function save() {
    tester.errors = {};
    await form.submit(
      async () => {
        const provider = await api.post<Provider & { webhook_url?: string }>(`${session.base}/providers`, {
          name: name.trim(),
          website: website.trim(),
          format,
          url: format === "webhook" ? "" : url.trim(),
          mapping: complete(),
        });
        onsaved();
        if (provider.webhook_url) webhook = provider.webhook_url;
        else close();
      },
      { name: required(name, "Enter a name."), url: urlProblem() },
    );
  }
  function close() {
    open = false;
    name = website = url = "";
    webhook = result = undefined;
    mapping = emptyMapping();
    rows = { state_values: [], kind_values: [], impact_values: [] };
  }
</script>

<Dialog
  bind:open
  title={webhook ? "Provider added" : "Add custom provider"}
  size="lg"
  persistent={Boolean(webhook)}
  onsubmit={webhook ? undefined : save}
  onclose={() => webhook && close()}
>
  {#if webhook}
    <div class="stack">
      <p>
        Send announcements as JSON to this address with a POST request. It contains a token, so treat it like
        a password. It is shown only once.
      </p>
      <CodeBlock code={webhook} title="Webhook address" wrap />
    </div>
  {:else}
    <div class="stack">
      <div class="form-grid">
        <Field label="Name" error={form.errors.name}><Input bind:value={name} autofocus /></Field>
        <Field label="Website" optional error={form.errors.website}>
          <Input bind:value={website} type="url" placeholder="https://" />
        </Field>
      </div>
      <Field
        label="Format"
        error={errors.format}
        help={{
          statuspage:
            "Pages run by Atlassian Statuspage and compatible services. The address of the page is enough.",
          rss: undefined,
          atom: undefined,
          json: "Any JSON document that contains a list of announcements.",
          webhook: "The provider or a script sends announcements to Monitorly.",
        }[format]}
      >
        <Select
          bind:value={format}
          onchange={() => (result = undefined)}
          options={(["statuspage", "rss", "atom", "json", "webhook"] as const).map((f) => ({
            value: f,
            label: formatNames[f],
          }))}
        />
      </Field>
      {#if format !== "webhook"}
        <Field label="Address of the feed" error={errors.url}>
          <Input
            bind:value={url}
            mono
            type="url"
            placeholder={format === "statuspage" ? "https://status.example.com" : "https://example.com/feed"}
          />
        </Field>
      {/if}
      {#if format === "json" || format === "webhook"}<MappingEditor bind:mapping bind:rows {errors} />{/if}
      {#if result}
        <Callout tone={result.ok ? "success" : "danger"} title={result.message}>
          {#if result.ok && !result.items.length}The feed is readable but contains no announcements at the
            moment.{/if}
        </Callout>
        {#if result.items.length}
          <div class="preview" aria-label={plural(result.items.length, "announcement")}>
            {#each result.items.slice(0, 3) as item (item.id)}<AnnouncementItem {item} />{/each}
          </div>
        {/if}
      {/if}
    </div>
  {/if}
  {#snippet footer()}
    {#if webhook}
      <Button variant="primary" onclick={close}>I have stored the address</Button>
    {:else}
      {#if format !== "webhook"}<Button loading={tester.busy} onclick={test}>Test feed</Button>{/if}
      <span class="grow"></span>
      <Button onclick={close}>Cancel</Button>
      <Button type="submit" variant="primary" loading={form.busy}>Add provider</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .preview {
    margin-top: calc(-1 * var(--sp-3));
  }
</style>
