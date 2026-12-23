<script lang="ts">
  import SchemaForm from "../../components/SchemaForm.svelte";
  import { api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { number } from "../../lib/format";
  import { capabilities, type Capability } from "../../lib/plugins";
  import { session } from "../../lib/session.svelte";
  import type { JsonObject, Plugin } from "../../lib/types";
  import { Button, Callout, Field, Select, Table } from "../../ui";

  /** Reads a data source of the plugin on request and shows what it returns. */
  interface Props {
    plugin: Plugin;
  }
  let { plugin }: Props = $props();

  type Cell = string | number | boolean | null;
  const PREVIEW = 100;
  const sources = $derived(capabilities(plugin.manifest).filter((c) => c.type === "data_source"));
  let chosen = $state<string>();
  const source = $derived<Capability | undefined>(sources.find((s) => s.id === chosen) ?? sources[0]);
  let config = $state<JsonObject>({});
  let data = $state<{ columns: string[]; rows: Cell[][] }>();
  const form = new Form({ inline: true });

  const text = (cell: Cell) =>
    cell === null ? "–" : typeof cell === "boolean" ? (cell ? "Yes" : "No") : String(cell);

  async function read() {
    data = undefined;
    await form.submit(async () => {
      data = await api.post(`${session.base}/plugins/${plugin.id}/sources/${source?.id}`, {
        config: $state.snapshot(config),
      });
    });
  }
</script>

<form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void read())}>
  {#if sources.length > 1}
    <Field label="Source">
      <Select
        value={source?.id ?? ""}
        options={sources.map((s) => ({ value: s.id, label: s.name }))}
        onchange={(id) => ((chosen = id), (config = {}), (data = undefined), (form.errors = {}))}
      />
    </Field>
  {/if}
  {#key source?.id}
    <SchemaForm schema={source?.config_schema} bind:value={config} errors={form.errors} />
  {/key}
  <div>
    <Button type="submit" loading={form.busy} disabled={!plugin.enabled}>
      Read {sources.length > 1 ? "source" : (source?.name ?? "source")}
    </Button>
  </div>
  {#if form.message}<Callout tone="danger" title="The source could not be read">{form.message}</Callout>{/if}
  {#if data?.rows.length}
    <Table caption={source?.name ?? "Data"} dense>
      {#snippet head()}<tr>
          {#each data?.columns as column, i (i)}<th>{column}</th>{/each}
        </tr>{/snippet}
      {#each data.rows.slice(0, PREVIEW) as row, i (i)}
        <tr>
          {#each row as cell, k (k)}<td>{text(cell)}</td>{/each}
        </tr>
      {/each}
    </Table>
    {#if data.rows.length > PREVIEW}<p class="small muted">
        The first {PREVIEW} of {number(data.rows.length)} rows.
      </p>{/if}
  {:else if data}<p class="muted">The source returned no rows.</p>{/if}
</form>
