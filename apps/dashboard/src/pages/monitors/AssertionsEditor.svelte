<script lang="ts">
  import { opNames, opTakesValue, sourceNames } from "../../lib/assertions";
  import type { Assertion, AssertionOp, AssertionSource } from "../../lib/types";
  import { Button, IconButton, Input, Select } from "../../ui";

  interface Props {
    assertions: Assertion[];
    disabled?: boolean;
  }
  let { assertions = $bindable(), disabled = false }: Props = $props();
  const sources = Object.entries(sourceNames).map(([value, label]) => ({
    value: value as AssertionSource,
    label,
  }));
  const ops = $derived((source: AssertionSource) =>
    (Object.entries(opNames) as [AssertionOp, string][])
      .filter(([op]) =>
        source === "status" || source === "latency_ms"
          ? ["equals", "not_equals", "greater_than", "less_than"].includes(op)
          : source === "body"
            ? ["contains", "not_contains", "matches", "equals"].includes(op)
            : true,
      )
      .map(([value, label]) => ({ value, label })),
  );
</script>

<div class="stack tight">
  {#each assertions as a, i (i)}
    <div class="line" role="group" aria-label="Condition {i + 1}">
      <Select
        aria-label="Look at"
        bind:value={a.source}
        options={sources}
        {disabled}
        onchange={(source) => {
          if (!ops(source).some((o) => o.value === a.op)) a.op = ops(source)[0].value;
          if (source !== "json" && source !== "header") a.path = "";
        }}
      />
      {#if a.source === "json" || a.source === "header"}
        <Input
          bind:value={a.path}
          mono
          placeholder={a.source === "json" ? "data.status" : "Content-Type"}
          aria-label={a.source === "json" ? "JSON path" : "Header name"}
          {disabled}
        />
      {/if}
      <Select aria-label="Comparison" bind:value={a.op} options={ops(a.source)} {disabled} />
      {#if opTakesValue(a.op)}
        <Input
          bind:value={a.value}
          mono
          placeholder={a.op === "matches" ? "Regular expression" : "Value"}
          aria-label="Expected value"
          {disabled}
        />
      {/if}
      <IconButton
        icon="trash"
        label="Remove condition {i + 1}"
        {disabled}
        onclick={() => (assertions = assertions.filter((_, k) => k !== i))}
      />
    </div>
  {/each}
  <div>
    <Button
      size="sm"
      icon="plus"
      {disabled}
      onclick={() => (assertions = [...assertions, { source: "body", path: "", op: "contains", value: "" }])}
    >
      Add condition
    </Button>
  </div>
</div>

<style>
  .line {
    display: flex;
    gap: 6px;
  }
  .line > :global(*) {
    flex: 1 1 0;
  }
  .line > :global(.icon-btn) {
    flex: none;
  }
  @media (max-width: 640px) {
    .line {
      flex-wrap: wrap;
      padding-bottom: var(--sp-2);
      border-bottom: 1px solid var(--border);
    }
    .line > :global(*) {
      flex-basis: 40%;
    }
  }
</style>
