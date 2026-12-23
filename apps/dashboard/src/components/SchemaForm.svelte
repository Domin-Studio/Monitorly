<script lang="ts">
  import { untrack } from "svelte";
  import { isSensitive, schemaDefault } from "../lib/schema";
  import type { JsonObject, JsonSchema } from "../lib/types";
  import { Button, Field, IconButton, Input, Select, Switch, TagInput } from "../ui";
  import SchemaForm from "./SchemaForm.svelte";
  import SecretInput from "./SecretInput.svelte";

  interface Props {
    schema: JsonSchema | null | undefined;
    value?: JsonObject;
    /** Keyed by path, e.g. `targets[2].url`. */
    errors?: Record<string, string>;
    path?: string;
    disabled?: boolean;
    /** Offer vault references in text fields. */
    secrets?: boolean;
  }
  let {
    schema,
    value = $bindable({}),
    errors = {},
    path = "",
    disabled = false,
    secrets = false,
  }: Props = $props();
  const fields = $derived(Object.entries(schema?.properties ?? {}));

  $effect(() => {
    // Defaults become real values, so what the form shows is what gets saved.
    const missing = fields.filter(
      ([name, s]) => untrack(() => value[name]) === undefined && s.default !== undefined,
    );
    if (missing.length) {
      untrack(
        () => (value = { ...value, ...Object.fromEntries(missing.map(([n, s]) => [n, schemaDefault(s)])) }),
      );
    }
  });

  const set = (name: string, next: unknown) => {
    const copy = { ...value };
    if (next === null || next === "" || next === undefined) delete copy[name];
    else copy[name] = next;
    value = copy;
  };
  const at = (name: string) => (path ? `${path}.${name}` : name);
</script>

{#each fields as [name, field] (name)}
  {const label = $derived(field.title ?? name.replaceAll("_", " ").replace(/^./, (c) => c.toUpperCase()))}
  {const optional = $derived(!schema?.required?.includes(name))}
  {const error = $derived(errors[at(name)] ?? errors[`config.${at(name)}`])}
  {#if field.type === "boolean"}
    <Switch
      {label}
      help={field.description}
      {disabled}
      checked={Boolean(value[name])}
      onchange={(on) => (value = { ...value, [name]: on })}
    />
  {:else if field.type === "object"}
    <fieldset class="nested">
      <legend>{label}</legend>
      {#if field.description}<p class="muted small">{field.description}</p>{/if}
      <SchemaForm
        schema={field}
        bind:value={() => value[name] ?? {}, (next) => set(name, next)}
        {errors}
        path={at(name)}
        {disabled}
        {secrets}
      />
    </fieldset>
  {:else if field.type === "array" && field.items?.type === "object"}
    <fieldset class="nested">
      <legend>{label}</legend>
      {#if field.description}<p class="muted small">{field.description}</p>{/if}
      {#each (value[name] ?? []) as JsonObject[] as item, i (i)}
        <div class="item">
          <div class="stack grow">
            <SchemaForm
              schema={field.items}
              bind:value={
                () => item,
                (next) =>
                  set(
                    name,
                    (value[name] as JsonObject[]).map((v, k) => (k === i ? next : v)),
                  )
              }
              {errors}
              path="{at(name)}[{i}]"
              {disabled}
              {secrets}
            />
          </div>
          <IconButton
            icon="trash"
            label="Remove entry {i + 1}"
            {disabled}
            onclick={() =>
              set(
                name,
                (value[name] as JsonObject[]).filter((_, k) => k !== i),
              )}
          />
        </div>
      {/each}
      <div>
        <Button size="sm" icon="plus" {disabled} onclick={() => set(name, [...(value[name] ?? []), {}])}>
          Add entry
        </Button>
      </div>
    </fieldset>
  {:else}
    <Field {label} help={field.description} {optional} {error}>
      {#if field.enum}
        <Select
          value={value[name] ?? (optional ? "" : undefined)}
          options={[
            ...(optional ? [{ value: "", label: "Not set" }] : []),
            ...field.enum.map((v) => ({ value: v, label: String(v) })),
          ]}
          {disabled}
          onchange={(next) => set(name, next)}
        />
      {:else if field.type === "number" || field.type === "integer"}
        <Input
          type="number"
          min={field.minimum}
          max={field.maximum}
          step={field.type === "integer" ? 1 : "any"}
          {disabled}
          bind:value={() => value[name] ?? null, (next) => set(name, next)}
        />
      {:else if field.type === "array"}
        <TagInput
          {disabled}
          bind:values={
            () => ((value[name] ?? []) as unknown[]).map(String),
            (next) =>
              set(
                name,
                field.items?.type === "number" || field.items?.type === "integer"
                  ? next.map(Number).filter(Number.isFinite)
                  : next,
              )
          }
        />
      {:else if secrets}
        <SecretInput
          sensitive={isSensitive(field)}
          mono={isSensitive(field) || field.format === "uri"}
          {disabled}
          bind:value={() => value[name] ?? "", (next) => set(name, next)}
        />
      {:else}
        <Input
          type={isSensitive(field) ? "password" : field.format === "uri" ? "url" : "text"}
          autocomplete={isSensitive(field) ? "new-password" : "off"}
          {disabled}
          bind:value={() => value[name] ?? "", (next) => set(name, next)}
        />
      {/if}
    </Field>
  {/if}
{/each}

<style>
  .nested {
    display: grid;
    gap: var(--sp-3);
    padding: var(--sp-3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  legend {
    padding: 0 6px;
    margin-left: -6px;
    font-size: var(--fs-sm);
    font-weight: 550;
  }
  .item {
    display: flex;
    gap: var(--sp-2);
    padding-bottom: var(--sp-3);
    border-bottom: 1px solid var(--border);
  }
</style>
