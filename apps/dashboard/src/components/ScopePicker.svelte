<script lang="ts">
  import { target } from "../lib/monitors";
  import type { Monitor, MonitorGroup, RuleScope } from "../lib/types";
  import { Field, PickList, Segmented } from "../ui";

  interface Props {
    scope: RuleScope;
    monitors: Monitor[];
    groups: MonitorGroup[];
    error?: string;
    disabled?: boolean;
  }
  let { scope = $bindable(), monitors, groups, error, disabled = false }: Props = $props();
  const items = $derived.by(() => {
    if (scope.kind === "monitors")
      return monitors.map((m) => ({ id: m.id, label: m.name, hint: target(m.spec) }));
    if (scope.kind === "groups") return groups.map((g) => ({ id: g.id, label: g.name }));
    return [...new Set(monitors.flatMap((m) => m.tags))].sort().map((t) => ({ id: t, label: t }));
  });
</script>

<Field label="Applies to" group {error}>
  <div class="stack tight">
    <Segmented
      label="Applies to"
      {disabled}
      value={scope.kind}
      options={[
        { value: "everything", label: "Everything" },
        { value: "monitors", label: "Monitors" },
        { value: "groups", label: "Groups" },
        { value: "tags", label: "Tags" },
      ]}
      onchange={(kind) => (scope = kind === "everything" ? { kind } : { kind, values: [] })}
    />
    {#if scope.kind !== "everything"}
      <PickList
        label={scope.kind}
        {items}
        {disabled}
        empty={scope.kind === "groups"
          ? "There are no groups yet."
          : scope.kind === "tags"
            ? "No monitor has a tag yet."
            : "There are no monitors yet."}
        bind:selected={
          () => (scope.kind === "everything" ? [] : scope.values),
          (values) => scope.kind !== "everything" && (scope = { kind: scope.kind, values })
        }
      />
    {/if}
  </div>
</Field>
