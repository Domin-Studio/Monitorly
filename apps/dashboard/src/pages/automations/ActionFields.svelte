<script lang="ts">
  import DurationInput from "../../components/DurationInput.svelte";
  import SchemaForm from "../../components/SchemaForm.svelte";
  import { severityNames } from "../../lib/incidents";
  import { session } from "../../lib/session.svelte";
  import type {
    AutomationAction,
    Json,
    JsonObject,
    JsonSchema,
    Monitor,
    NotificationChannel,
    Plugin,
  } from "../../lib/types";
  import { target } from "../../lib/monitors";
  import { Checkbox, Field, Input, PickList, Segmented, Select, Textarea } from "../../ui";
  import HeadersEditor from "../monitors/HeadersEditor.svelte";

  interface Props {
    action: AutomationAction;
    at: string;
    errors: Record<string, string>;
    channels: NotificationChannel[];
    monitors: Monitor[];
    plugins: Plugin[];
    disabled?: boolean;
  }
  let { action = $bindable(), at, errors, channels, monitors, plugins, disabled = false }: Props = $props();
  const steps = $derived(
    plugins.flatMap((p) =>
      ((p.manifest.capabilities ?? []) as JsonObject[])
        .filter((c) => c.type === "action")
        .map((c) => ({
          value: `${p.id}/${c.id}`,
          label: `${p.name}: ${c.name}`,
          schema: c.input_schema as JsonSchema | null,
        })),
    ),
  );
  const choice = $derived(action.kind === "plugin" ? `${action.plugin_id}/${action.action}` : "");
  const schema = $derived(steps.find((s) => s.value === choice)?.schema);
</script>

<div class="stack">
  {#if action.kind === "http"}
    <div class="request">
      <Field label="Method">
        <Select
          bind:value={action.method}
          {disabled}
          options={["POST", "GET", "PUT", "PATCH", "DELETE"].map((m) => ({ value: m, label: m }))}
        />
      </Field>
      <Field label="Address" error={errors[`${at}.url`]}>
        <Input mono bind:value={action.url} {disabled} placeholder="https://deploy.example.com/restart" />
      </Field>
    </div>
    <Field label="Headers" group optional error={errors.headers}>
      <HeadersEditor bind:headers={action.headers} {disabled} />
    </Field>
    {#if action.method !== "GET"}
      <Field label="Body" optional>
        <Textarea
          mono
          rows={4}
          bind:value={action.body}
          {disabled}
          placeholder={'{"service": "{{event.monitor.name}}"}'}
        />
      </Field>
    {/if}
    {#if session.can("org:write")}
      <Checkbox
        bind:checked={action.allow_private}
        {disabled}
        label="Allow private and loopback addresses"
        help="Needed for a service in your own network. The instance settings must permit it as well."
      />
    {/if}
  {:else if action.kind === "notify"}
    <Field label="Channel" error={errors[`${at}.channel_id`]}>
      <Select
        bind:value={action.channel_id}
        {disabled}
        options={[
          {
            value: "",
            label: channels.length ? "Select a channel" : "There are no channels yet",
            disabled: true,
          },
          ...channels.map((c) => ({ value: c.id, label: c.name })),
        ]}
      />
    </Field>
    <Field label="Title" error={errors[`${at}.title`]}><Input bind:value={action.title} {disabled} /></Field>
    <Field label="Message" optional><Textarea rows={2} bind:value={action.message} {disabled} /></Field>
  {:else if action.kind === "create_incident"}
    <Field label="Title" error={errors[`${at}.title`]}><Input bind:value={action.title} {disabled} /></Field>
    <Field label="Message" optional><Textarea rows={2} bind:value={action.message} {disabled} /></Field>
    <Field label="Severity" group>
      <Segmented
        label="Severity"
        bind:value={action.severity}
        {disabled}
        options={(["minor", "major", "critical"] as const).map((s) => ({
          value: s,
          label: severityNames[s],
        }))}
      />
    </Field>
  {:else if action.kind === "resolve_incident"}
    <Field label="Message" optional help="Resolves open incidents of the monitor the event is about.">
      <Input bind:value={action.message} {disabled} />
    </Field>
  {:else if action.kind === "plugin"}
    <Field label="Step" error={errors[`${at}.plugin`]}>
      <Select
        {disabled}
        value={steps.some((s) => s.value === choice) ? choice : ""}
        options={[
          { value: "", label: steps.length ? "Select a step" : "No plugin offers one", disabled: true },
          ...steps,
        ]}
        onchange={(v) => {
          const [plugin_id, name] = v.split("/");
          action = { kind: "plugin", plugin_id, action: name, input: {} };
        }}
      />
    </Field>
    {#if schema}<SchemaForm
        {schema}
        secrets
        {disabled}
        bind:value={
          () => (action.kind === "plugin" ? ((action.input ?? {}) as JsonObject) : {}),
          (v) => action.kind === "plugin" && (action.input = v as Json)
        }
      />{/if}
  {:else}
    {#if action.kind === "start_maintenance"}
      <div class="form-grid">
        <Field label="Title" error={errors[`${at}.title`]}>
          <Input bind:value={action.title} {disabled} />
        </Field>
        <Field label="Duration" error={errors[`${at}.duration`]}>
          <DurationInput
            units={["minutes", "hours", "days"]}
            {disabled}
            bind:value={
              () => (action.kind === "start_maintenance" ? action.duration_secs : 0),
              (v) => action.kind === "start_maintenance" && (action.duration_secs = v ?? 0)
            }
          />
        </Field>
      </div>
    {/if}
    <Field label="Monitors" group error={errors[`${at}.monitor_ids`]}>
      <PickList
        label="Monitors"
        {disabled}
        items={monitors.map((m) => ({ id: m.id, label: m.name, hint: target(m.spec) }))}
        bind:selected={action.monitor_ids}
        maxHeight={180}
        empty="There are no monitors yet."
      />
    </Field>
  {/if}
</div>

<style>
  .request {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: var(--sp-3);
  }
</style>
