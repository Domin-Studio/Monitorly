<script lang="ts" module>
  export interface ValueRow {
    word: string;
    meaning: string;
  }
  export type ValueRows = Record<"state_values" | "kind_values" | "impact_values", ValueRow[]>;
</script>

<script lang="ts">
  import Disclosure from "../../components/Disclosure.svelte";
  import { mappingPaths } from "../../lib/providers";
  import type { JsonMapping } from "../../lib/types";
  import { Button, Field, IconButton, Input, Select } from "../../ui";

  interface Props {
    mapping: JsonMapping;
    rows: ValueRows;
    errors?: Record<string, string>;
  }
  let { mapping = $bindable(), rows = $bindable(), errors = {} }: Props = $props();
  const tables = [
    { key: "state_values", title: "State", choices: ["scheduled", "active", "resolved"] },
    { key: "kind_values", title: "Kind", choices: ["incident", "maintenance"] },
    { key: "impact_values", title: "Impact", choices: ["none", "minor", "major", "critical"] },
  ] as const;
  const used = $derived(mappingPaths.filter((p) => mapping[p.key]).length);
</script>

<Disclosure label="Field mapping" hint={used ? `${used} set` : "Common names are recognised"} open={used > 0}>
  <div class="stack">
    <p class="muted small">
      Paths use dots, for example <code>data.incidents</code>. The first one points to the list, the others
      start at one entry of it. Leave a path empty to try common names.
    </p>
    <div class="form-grid">
      {#each mappingPaths as p (p.key)}
        <Field label={p.label} optional error={errors[`mapping.${p.key}`]}>
          <Input mono bind:value={mapping[p.key]} placeholder={p.example} />
        </Field>
      {/each}
    </div>
    {#each tables as table (table.key)}
      <Field
        label="Words the feed uses for: {table.title.toLowerCase()}"
        group
        optional
        error={errors[`mapping.${table.key}`]}
      >
        <div class="stack tight">
          {#each rows[table.key] as row, i (i)}
            <div class="line">
              <Input bind:value={row.word} mono aria-label="Word in the feed" placeholder="ongoing" />
              <span class="muted">means</span>
              <Select
                bind:value={row.meaning}
                aria-label="Meaning"
                options={table.choices.map((c) => ({ value: c as string, label: c }))}
              />
              <IconButton
                icon="trash"
                label="Remove"
                onclick={() => (rows[table.key] = rows[table.key].filter((_, k) => k !== i))}
              />
            </div>
          {/each}
          <div>
            <Button
              size="sm"
              icon="plus"
              onclick={() => rows[table.key].push({ word: "", meaning: table.choices[0] })}
            >
              Add word
            </Button>
          </div>
        </div>
      </Field>
    {/each}
  </div>
</Disclosure>

<style>
  .line {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(110px, 1fr) auto;
    align-items: center;
    gap: 8px;
  }
</style>
