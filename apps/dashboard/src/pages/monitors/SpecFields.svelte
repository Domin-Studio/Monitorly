<script lang="ts">
  import Disclosure from "../../components/Disclosure.svelte";
  import DurationInput from "../../components/DurationInput.svelte";
  import SchemaForm from "../../components/SchemaForm.svelte";
  import SecretInput from "../../components/SecretInput.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import { defaultHttp } from "../../lib/monitors";
  import type { Agent, CheckSpec, PluginMonitorKind } from "../../lib/types";
  import {
    Button,
    Callout,
    Field,
    IconButton,
    Input,
    Segmented,
    Select,
    Switch,
    TagInput,
    Textarea,
  } from "../../ui";
  import HeadersEditor from "./HeadersEditor.svelte";
  import HttpFields from "./HttpFields.svelte";
  import { sourceNames } from "../../lib/assertions";
  import { move } from "../../lib/overview";

  interface Props {
    spec: CheckSpec;
    errors: Record<string, string>;
    agents: Agent[];
    locations: string[];
    plugins: PluginMonitorKind[];
  }
  let { spec = $bindable(), errors, agents, locations, plugins }: Props = $props();
  const records = ["A", "AAAA", "CNAME", "MX", "NS", "TXT", "SOA", "SRV", "CAA", "PTR"];
  const gamePorts = { source: 27015, minecraft_java: 25565, minecraft_bedrock: 19132, fivem: 30120 };
  const scripts = $derived([
    ...new Set(agents.filter((a) => !locations.length || locations.includes(a.id)).flatMap((a) => a.scripts)),
  ]);
  const pluginId = $derived(spec.type === "plugin" ? spec.plugin_id : undefined);
  const plugin = $derived(plugins.find((p) => p.plugin_id === pluginId));
  const nullable = (text: unknown) => String(text ?? "") || null;
</script>

{#snippet hostPort(target: { host: string; port: number }, placeholder: string)}
  <div class="host">
    <Field label="Host" error={errors.host}><SecretInput bind:value={target.host} {placeholder} /></Field>
    <Field label="Port" error={errors.port}>
      <Input
        type="number"
        min="1"
        max="65535"
        bind:value={() => target.port, (v) => (target.port = Number(v))}
      />
    </Field>
  </div>
{/snippet}

{#snippet exchange(target: { send: string | null; expect: string | null })}
  <Disclosure label="Send a message and check the reply" open={Boolean(target.send || target.expect)}>
    <Field label="Send" optional>
      <Textarea mono rows={2} bind:value={() => target.send ?? "", (v) => (target.send = v || null)} />
    </Field>
    <Field label="Reply contains" optional>
      <Input mono bind:value={() => target.expect ?? "", (v) => (target.expect = nullable(v))} />
    </Field>
  </Disclosure>
{/snippet}

{#if spec.type === "http"}
  <HttpFields bind:http={spec} {errors} />
{:else if spec.type === "steps"}
  {const s = $derived(spec)}
  {#each spec.steps as step, i (i)}
    <fieldset class="step">
      <legend>Step {i + 1}</legend>
      <div class="step-head">
        <Input bind:value={step.name} aria-label="Name of step {i + 1}" />
        <IconButton
          icon="arrow-up"
          label="Move step up"
          disabled={i === 0}
          onclick={() => (s.steps = move(s.steps, i, i - 1))}
        />
        <IconButton
          icon="arrow-down"
          label="Move step down"
          disabled={i === spec.steps.length - 1}
          onclick={() => (s.steps = move(s.steps, i, i + 1))}
        />
        <IconButton
          icon="trash"
          label="Remove step"
          disabled={spec.steps.length === 1}
          onclick={() => (s.steps = s.steps.filter((_, k) => k !== i))}
        />
      </div>
      <HttpFields bind:http={step.request} {errors} prefix="steps.{i}." />
      <Field
        label="Keep values for later steps"
        group
        help={"Use them as {{var:NAME}} in any later URL, header or body."}
      >
        <div class="stack tight">
          {#each step.extract as rule, k (k)}
            <div class="extract">
              <Input bind:value={rule.var} mono placeholder="NAME" aria-label="Variable name" />
              <Select
                bind:value={rule.source}
                aria-label="Read from"
                options={(["json", "header", "body"] as const).map((s) => ({
                  value: s,
                  label: sourceNames[s],
                }))}
              />
              <Input
                bind:value={rule.path}
                mono
                placeholder={rule.source === "body"
                  ? "id=(\\d+)"
                  : rule.source === "json"
                    ? "data.token"
                    : "Location"}
                aria-label={rule.source === "body"
                  ? "Regular expression with one group"
                  : "Path or header name"}
              />
              <IconButton
                icon="trash"
                label="Remove value"
                onclick={() => (step.extract = step.extract.filter((_, n) => n !== k))}
              />
            </div>
          {/each}
          <div>
            <Button
              size="sm"
              icon="plus"
              onclick={() => (step.extract = [...step.extract, { var: "", source: "json", path: "" }])}
            >
              Add value
            </Button>
          </div>
        </div>
      </Field>
    </fieldset>
  {/each}
  <div>
    <Button
      icon="plus"
      disabled={spec.steps.length >= 20}
      onclick={() => {
        s.steps = [...s.steps, { name: `Step ${s.steps.length + 1}`, request: defaultHttp(), extract: [] }];
      }}
    >
      Add step
    </Button>
  </div>
{:else if spec.type === "tcp"}
  {@render hostPort(spec, "db.example.com")}
  {@render exchange(spec)}
{:else if spec.type === "udp"}
  {const s = $derived(spec)}
  {@render hostPort(spec, "ns1.example.com")}
  <Callout>UDP has no handshake. The check needs a payload that makes the service answer.</Callout>
  <Field label="Payload"><Textarea mono rows={2} bind:value={spec.payload} /></Field>
  <Field label="Reply contains" optional>
    <Input mono bind:value={() => s.expect ?? "", (v) => (s.expect = nullable(v))} />
  </Field>
  <Switch label="Payload and reply are hexadecimal" bind:checked={spec.hex} />
{:else if spec.type === "ping"}
  {const s = $derived(spec)}
  <Field label="Host" error={errors.host}>
    <SecretInput bind:value={spec.host} placeholder="198.51.100.1" />
  </Field>
  <div class="form-grid">
    <Field label="Packets per check" error={errors.count}>
      <Input type="number" min="1" max="10" bind:value={() => s.count, (v) => (s.count = Number(v))} />
    </Field>
    <Field label="Down when packet loss is above">
      <Input
        type="number"
        min="0"
        max="100"
        suffix="%"
        bind:value={() => s.max_loss_pct, (v) => (s.max_loss_pct = Number(v))}
      />
    </Field>
  </div>
{:else if spec.type === "dns"}
  {const s = $derived(spec)}
  <div class="record">
    <Field label="Record" error={errors.record}>
      <Select bind:value={spec.record} options={records.map((r) => ({ value: r, label: r }))} />
    </Field>
    <Field label="Name" error={errors.name}>
      <SecretInput bind:value={spec.name} placeholder="example.com" />
    </Field>
  </div>
  <Field
    label="Expected values"
    optional
    help="Every value listed must be in the answer. Leave empty to accept any answer."
  >
    <TagInput bind:values={spec.expected} mono placeholder="203.0.113.10" />
  </Field>
  {#if spec.expected.length}<Switch
      label="Nothing else may be in the answer"
      bind:checked={spec.exact}
    />{/if}
  <Field
    label="DNS server"
    optional
    help="Address with optional port. Empty uses the system's resolver."
    error={errors.resolver}
  >
    <Input
      mono
      placeholder="1.1.1.1"
      bind:value={() => s.resolver ?? "", (v) => (s.resolver = nullable(v))}
    />
  </Field>
{:else if spec.type === "tls"}
  {const s = $derived(spec)}
  {@render hostPort(spec, "example.com")}
  <div class="form-grid">
    <Field label="Degraded before expiry">
      <Input
        type="number"
        min="1"
        suffix="days"
        bind:value={() => s.warn_days, (v) => (s.warn_days = Number(v))}
      />
    </Field>
    <Field label="Down before expiry">
      <Input
        type="number"
        min="0"
        suffix="days"
        bind:value={() => s.critical_days, (v) => (s.critical_days = Number(v))}
      />
    </Field>
  </div>
  <Field label="Server name" optional help="Sent as SNI when it differs from the host.">
    <Input mono bind:value={() => s.server_name ?? "", (v) => (s.server_name = nullable(v))} />
  </Field>
  <Switch label="Verify the certificate chain" bind:checked={spec.verify_chain} />
{:else if spec.type === "domain"}
  {const s = $derived(spec)}
  <Field label="Domain" error={errors.domain}>
    <Input bind:value={spec.domain} mono placeholder="example.com" />
  </Field>
  <div class="form-grid">
    <Field label="Degraded before expiry">
      <Input
        type="number"
        min="1"
        suffix="days"
        bind:value={() => s.warn_days, (v) => (s.warn_days = Number(v))}
      />
    </Field>
    <Field label="Down before expiry">
      <Input
        type="number"
        min="0"
        suffix="days"
        bind:value={() => s.critical_days, (v) => (s.critical_days = Number(v))}
      />
    </Field>
  </div>
  <Field label="Expected nameservers" optional help="The list at the registry must match exactly.">
    <TagInput bind:values={spec.expected_nameservers} mono placeholder="ns1.example.net" />
  </Field>
{:else if spec.type === "websocket"}
  <Field label="URL" error={errors.url}>
    <SecretInput bind:value={spec.url} placeholder="wss://example.com/socket" />
  </Field>
  <Field label="Headers" group><HeadersEditor bind:headers={spec.headers} /></Field>
  {@render exchange(spec)}
  <Switch label="Verify the certificate" bind:checked={spec.verify_tls} />
{:else if spec.type === "database"}
  {const s = $derived(spec)}
  <Field label="Database">
    <Select
      bind:value={spec.engine}
      options={[
        { value: "postgres", label: "PostgreSQL" },
        { value: "mysql", label: "MySQL or MariaDB" },
        { value: "redis", label: "Redis or Valkey" },
        { value: "mongodb", label: "MongoDB" },
      ]}
    />
  </Field>
  <Field
    label="Connection URL"
    help={spec.engine === "mongodb"
      ? "Only the greeting is checked; Monitorly does not sign in."
      : "Stored encrypted in the vault. Use an account that can only read."}
    error={errors.url}
  >
    <SecretInput
      sensitive
      bind:value={spec.url}
      placeholder={{
        postgres: "postgres://user:password@host:5432/database",
        mysql: "mysql://user:password@host:3306/database",
        redis: "redis://:password@host:6379",
        mongodb: "mongodb://host:27017",
      }[spec.engine]}
    />
  </Field>
  {#if spec.engine === "postgres" || spec.engine === "mysql"}
    <Field label="Query" optional help="The check fails when the query returns an error.">
      <Textarea
        mono
        rows={2}
        placeholder="select 1"
        bind:value={() => s.query ?? "", (v) => (s.query = v || null)}
      />
    </Field>
  {/if}
{:else if spec.type === "game"}
  {const s = $derived(spec)}
  <Field label="Game">
    <Select
      bind:value={spec.protocol}
      options={[
        { value: "source", label: "Source and Steam servers (CS2, Rust, ARK, Valheim)" },
        { value: "minecraft_java", label: "Minecraft Java Edition" },
        { value: "minecraft_bedrock", label: "Minecraft Bedrock Edition" },
        { value: "fivem", label: "FiveM" },
      ]}
      onchange={(protocol) => {
        if (Object.values(gamePorts).includes(s.port)) s.port = gamePorts[protocol];
      }}
    />
  </Field>
  {@render hostPort(spec, "play.example.com")}
  <Field label="Fewest players" optional help="Down when fewer players are online.">
    <Input
      type="number"
      min="0"
      bind:value={() => s.min_players, (v) => (s.min_players = v === null ? null : Number(v))}
    />
  </Field>
{:else if spec.type === "docker"}
  <Field label="Container" help="Name or ID, as shown by docker ps." error={errors.container}>
    <Input bind:value={spec.container} mono placeholder="web-1" />
  </Field>
  <Switch label="Fail when the container's health check fails" bind:checked={spec.require_healthy} />
{:else if spec.type === "system"}
  {const s = $derived(spec)}
  <p class="muted">
    The monitor is down when any limit is exceeded. Leave a field empty to ignore that value.
  </p>
  <div class="form-grid">
    {#each [["max_cpu_pct", "CPU", "%"], ["max_memory_pct", "Memory", "%"], ["max_disk_pct", "Disk", "%"], ["max_load1", "Load, 1 minute", ""], ["max_network_mbps", "Network", "Mbit/s"]] as const as [key, label, unit] (key)}
      <Field {label} error={errors[key]}>
        <Input
          type="number"
          min="0"
          step="any"
          suffix={unit || undefined}
          bind:value={() => s[key], (v) => (s[key] = v === null ? null : Number(v))}
        />
      </Field>
    {/each}
    <Field label="Mount point" optional>
      <Input mono placeholder="All disks" bind:value={() => s.disk ?? "", (v) => (s.disk = nullable(v))} />
    </Field>
  </div>
{:else if spec.type === "process"}
  {const s = $derived(spec)}
  <div class="form-grid">
    <Field label="Process name" help="Exact name, without .exe." error={errors.name}>
      <Input bind:value={spec.name} mono placeholder="nginx" />
    </Field>
    <Field label="At least this many running">
      <Input type="number" min="1" bind:value={() => s.min_count, (v) => (s.min_count = Number(v))} />
    </Field>
  </div>
{:else if spec.type === "script"}
  {#if scripts.length}
    <Field label="Script" error={errors.name}>
      <Select
        bind:value={spec.name}
        options={[
          ...(spec.name && scripts.includes(spec.name)
            ? []
            : [{ value: spec.name, label: spec.name || "Choose a script" }]),
          ...scripts.map((s) => ({ value: s, label: s })),
        ]}
      />
    </Field>
  {:else}
    <Field label="Script name" error={errors.name}><Input bind:value={spec.name} mono /></Field>
  {/if}
  <Callout>
    Scripts are declared in the agent's own configuration file, under <code>[scripts]</code>. Monitorly only
    knows their names and cannot run anything else.
  </Callout>
{:else if spec.type === "heartbeat"}
  {const s = $derived(spec)}
  <Field label="Schedule" group>
    <div class="stack">
      <div>
        <Segmented
          label="Schedule type"
          value={spec.cron === null ? "interval" : "cron"}
          options={[
            { value: "interval", label: "Fixed interval" },
            { value: "cron", label: "Cron expression" },
          ]}
          onchange={(v) => {
            s.cron = v === "cron" ? "0 2 * * *" : null;
            s.timezone =
              v === "cron" ? (s.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone) : null;
          }}
        />
      </div>
      {#if spec.cron === null}
        <Field label="Expected every" error={errors.interval_secs}>
          <DurationInput
            units={["seconds", "minutes", "hours", "days"]}
            bind:value={() => s.interval_secs, (v) => (s.interval_secs = v ?? 0)}
          />
        </Field>
      {:else}
        <div class="form-grid">
          <Field
            label="Cron expression"
            help="Minute, hour, day of month, month, weekday."
            error={errors.cron}
          >
            <Input mono bind:value={() => s.cron ?? "", (v) => (s.cron = String(v))} />
          </Field>
          <Field label="Time zone of the job"><TimezoneSelect bind:value={spec.timezone} /></Field>
        </div>
      {/if}
    </div>
  </Field>
  <div class="form-grid">
    <Field
      label="Grace period"
      help="Extra time before a late heartbeat counts as missed."
      error={errors.grace_secs}
    >
      <DurationInput bind:value={() => s.grace_secs, (v) => (s.grace_secs = v ?? 0)} />
    </Field>
    <Field
      label="Longest run time"
      optional
      help="Applies when the job also reports its start."
      error={errors.max_runtime_secs}
    >
      <DurationInput
        units={["minutes", "hours"]}
        bind:value={() => s.max_runtime_secs, (v) => (s.max_runtime_secs = v)}
      />
    </Field>
  </div>
  <Switch
    label="Require a signature"
    help="Rejects heartbeats without a valid HMAC. Use it when the token might leak, for example in shared logs."
    bind:checked={spec.require_signature}
  />
{:else if spec.type === "plugin"}
  {#if plugin}
    {#if plugin.description}<p class="muted">{plugin.description}</p>{/if}
    <SchemaForm schema={plugin.config_schema} bind:value={spec.config} {errors} path="config" secrets />
  {:else}
    <Callout tone="warning">
      The plugin {spec.plugin_id} is disabled or was removed. The monitor cannot run until it is back.
    </Callout>
  {/if}
{/if}

<style>
  .host {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 110px;
    gap: var(--sp-3);
  }
  .record {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: var(--sp-3);
  }
  .step {
    display: grid;
    gap: var(--sp-4);
    padding: var(--sp-3) var(--sp-4) var(--sp-4);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .step legend {
    padding: 0 6px;
    margin-left: -6px;
    font-weight: 600;
  }
  .step-head {
    display: flex;
    gap: 4px;
  }
  .extract {
    display: grid;
    grid-template-columns: 1fr 130px 1.4fr auto;
    gap: 6px;
  }
  @media (max-width: 560px) {
    .extract {
      grid-template-columns: 1fr 1fr auto;
    }
  }
</style>
