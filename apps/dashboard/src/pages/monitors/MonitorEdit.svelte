<script lang="ts">
  import { untrack } from "svelte";
  import Disclosure from "../../components/Disclosure.svelte";
  import DurationInput from "../../components/DurationInput.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import WindowsEditor from "../../components/WindowsEditor.svelte";
  import { all, api } from "../../lib/api";
  import { unsavedGuard } from "../../lib/dirty.svelte";
  import { Form, required } from "../../lib/form.svelte";
  import { interval } from "../../lib/format";
  import { newCredentials } from "../../lib/fresh.svelte";
  import { go, route } from "../../lib/location.svelte";
  import {
    defaultSettings,
    defaultSpec,
    hostOf,
    isAgentOnly,
    kindName,
    KINDS,
    suggestName,
    target,
    validateSpec,
  } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type {
    Agent,
    CheckKind,
    CheckOutcome,
    Monitor,
    MonitorCreated,
    MonitorGroup,
    MonitorInput,
    PluginMonitorKind,
    Provider,
  } from "../../lib/types";
  import {
    Button,
    Callout,
    Checkbox,
    Field,
    Input,
    PickList,
    Select,
    Switch,
    TagInput,
    Textarea,
    toast,
  } from "../../ui";
  import OutcomeView from "./OutcomeView.svelte";
  import SpecFields from "./SpecFields.svelte";

  interface Props {
    id?: string;
  }
  let { id }: Props = $props();
  const base = session.base;

  const context = new Resource(async (signal) => {
    const [agents, groups, monitors, providers, plugins, existing] = await Promise.all([
      all<Agent>(`${base}/agents`),
      all<MonitorGroup>(`${base}/groups`),
      all<Monitor>(`${base}/monitors`),
      all<Provider>(`${base}/providers`),
      api.get<PluginMonitorKind[]>(`${base}/monitor-kinds`, undefined, { signal }).catch(() => []),
      id ? api.get<Monitor>(`${base}/monitors/${id}`, undefined, { signal }) : undefined,
    ]);
    if (!draft && existing) start(existing);
    return { agents, groups, monitors, providers, plugins };
  });

  let draft = $state<MonitorInput>();
  let named = $state(false);
  let outcome = $state<CheckOutcome>();
  let detected = $state<{ provider_id: string | null; evidence: string }>();
  let kindQuery = $state("");
  const form = new Form();
  const tester = new Form();
  const detector = new Form();
  const guard = unsavedGuard(() => draft && $state.snapshot(draft));

  function start(monitor: Monitor) {
    draft = structuredClone({
      name: monitor.name,
      description: monitor.description,
      group_id: monitor.group_id,
      tags: monitor.tags,
      spec: monitor.spec,
      settings: { ...defaultSettings(), ...monitor.settings },
      enabled: monitor.enabled,
    });
    named = true;
    guard.reset();
  }
  function choose(kind: CheckKind, plugin?: PluginMonitorKind) {
    const spec = defaultSpec(kind);
    if (spec.type === "plugin" && plugin) spec.plugin_id = plugin.plugin_id;
    const settings = defaultSettings();
    if (kind === "tls") settings.interval_secs = 21_600;
    if (kind === "domain") settings.interval_secs = 86_400;
    if (kind === "steps") settings.interval_secs = 300;
    if (isAgentOnly(kind)) settings.locations = [];
    draft = {
      name: "",
      description: "",
      group_id: route.query.get("group"),
      tags: [],
      spec,
      settings,
      enabled: true,
    };
    guard.reset();
  }
  const preset = untrack(() => route.query.get("type"));
  if (!untrack(() => id) && preset && KINDS.some((k) => k.kind === preset)) choose(preset as CheckKind);

  const kind = $derived(draft?.spec.type);
  const title = $derived(
    id
      ? `Edit ${draft?.name ?? "monitor"}`
      : kind
        ? `New ${kind === "plugin" ? "plugin" : kindName(kind)} monitor`
        : "New monitor",
  );
  const passive = $derived(kind === "heartbeat");
  const agentOnly = $derived(kind ? isAgentOnly(kind) : false);
  const kindGroups = $derived.by(() => {
    const needle = kindQuery.trim().toLowerCase();
    const shown = KINDS.filter((k) => `${k.name} ${k.text}`.toLowerCase().includes(needle));
    return [...new Set(shown.map((k) => k.group))].map((name) => ({
      name,
      items: shown.filter((k) => k.group === name),
    }));
  });
  const locations = $derived([
    ...(agentOnly || !context.data ? [] : [{ id: "server", label: "Main server", hint: "" }]),
    ...(context.data?.agents ?? []).map((a) => ({
      id: a.id,
      label: a.name,
      hint: [
        a.location,
        !a.online && "offline",
        kind && !a.allowed_kinds.includes(kind) && a.allowed_kinds.length > 0 && "does not allow this type",
      ]
        .filter(Boolean)
        .join(", "),
    })),
  ]);

  // Until a name is typed it follows the target.
  $effect(() => {
    if (!draft || named) return;
    const suggestion = suggestName(draft.spec);
    untrack(() => draft && (draft.name = suggestion));
  });

  const problems = (d: MonitorInput) => ({
    ...validateSpec(d.spec),
    name: required(d.name, "Enter a name."),
    locations:
      !passive &&
      d.settings.locations.length === 0 &&
      (agentOnly ? "Choose at least one agent." : "Choose at least one location."),
    interval_secs:
      d.spec.type === "heartbeat"
        ? validateSpec(d.spec).interval_secs
        : d.settings.interval_secs < 10 && "Use at least 10 seconds.",
  });
  // The server names fields by their path in the body, e.g. `spec.url`.
  const errors = $derived(
    Object.fromEntries(
      Object.entries(form.errors).map(([key, text]) => [key.replace(/^(spec|settings)\./, ""), text]),
    ),
  );

  async function save() {
    const d = draft && $state.snapshot(draft);
    if (!d) return;
    if (passive) d.settings.locations = ["server"];
    await form.submit(async () => {
      if (id) {
        await api.patch(`${base}/monitors/${id}`, d);
        guard.release();
        toast.success("Monitor saved.");
        await go(`/monitors/${id}`);
        return;
      }
      const created = await api.post<MonitorCreated>(`${base}/monitors`, d);
      guard.release();
      if (created.heartbeat_token) {
        newCredentials.set(created.monitor.id, {
          token: created.heartbeat_token,
          secret: created.signing_secret,
        });
        await go(`/heartbeats/${created.monitor.id}`);
      } else {
        toast.success("Monitor created. The first result arrives within seconds.");
        await go(`/monitors/${created.monitor.id}`);
      }
    }, problems(d));
  }
  async function test() {
    if (!draft) return;
    const d = $state.snapshot(draft);
    outcome = undefined;
    const found = validateSpec(d.spec);
    form.errors = found;
    await tester.submit(async () => {
      outcome = await api.post<CheckOutcome>(`${base}/monitors/test`, { spec: d.spec, settings: d.settings });
    }, found);
  }
  async function detect() {
    if (!draft) return;
    const host = hostOf(draft.spec);
    await detector.submit(async () => {
      detected = await api.post(`${base}/monitors/detect-provider`, { host });
      const found = detected?.provider_id;
      if (found && draft && !draft.settings.provider_links.some((l) => l.provider_id === found))
        draft.settings.provider_links = [
          ...draft.settings.provider_links,
          { provider_id: found, components: [] },
        ];
    });
  }
</script>

<PageHeader {title} parent={{ label: "Monitors", href: "/monitors" }} />

{#if !draft && !id}
  <div class="stack loose">
    <div class="filter">
      <Input
        type="search"
        icon="search"
        placeholder="Search types"
        aria-label="Search monitor types"
        bind:value={kindQuery}
        autofocus
      />
    </div>
    {#each kindGroups as group (group.name)}
      <section>
        <h2>{group.name}</h2>
        <ul class="kinds">
          {#each group.items as k (k.kind)}
            <li>
              <button type="button" onclick={() => choose(k.kind)}>
                <strong>{k.name}</strong><span>{k.text}</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {:else}
      {#if !context.data?.plugins.length}<p class="muted">No type matches “{kindQuery}”.</p>{/if}
    {/each}
    {#if context.data?.plugins.length}
      <section>
        <h2>From plugins</h2>
        <ul class="kinds">
          {#each context.data.plugins as p (p.plugin_id)}
            <li>
              <button type="button" onclick={() => choose("plugin", p)}>
                <strong>{p.name}</strong><span>{p.description}</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  </div>
{:else}
  <Loadable source={context} what="the monitor">
    {#snippet children(data)}
      {#if draft}
        <form
          class="layout"
          novalidate
          onsubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <div class="stack loose main">
            <section class="stack">
              <h2>What to check</h2>
              <SpecFields
                bind:spec={draft.spec}
                {errors}
                agents={data.agents}
                locations={draft.settings.locations}
                plugins={data.plugins}
              />
            </section>

            <section class="stack">
              <h2>Name and group</h2>
              <Field label="Name" error={errors.name}>
                <Input bind:value={draft.name} oninput={() => (named = true)} />
              </Field>
              <div class="form-grid">
                <Field label="Group">
                  <Select
                    bind:value={draft.group_id}
                    options={[
                      { value: null as string | null, label: "Without group" },
                      ...data.groups.map((g) => ({ value: g.id as string | null, label: g.name })),
                    ]}
                  />
                </Field>
                <Field label="Tags" optional>
                  <TagInput
                    bind:values={draft.tags}
                    suggestions={[...new Set(data.monitors.flatMap((m) => m.tags))]}
                  />
                </Field>
              </div>
              <Field
                label="Notes"
                optional
                help="For your team, for example a link to the runbook. Never shown on status pages."
              >
                <Textarea bind:value={draft.description} rows={2} />
              </Field>
            </section>

            {#if !passive}
              <section class="stack">
                <h2>When and where</h2>
                <Field label="Check every" error={errors.interval_secs}>
                  <DurationInput
                    bind:value={
                      () => draft?.settings.interval_secs ?? null,
                      (v) => draft && (draft.settings.interval_secs = v ?? 0)
                    }
                  />
                </Field>
                <Field label={agentOnly ? "Agents" : "Locations"} group error={errors.locations}>
                  {#if agentOnly && !data.agents.length}
                    <Callout tone="warning">
                      This type runs on a host that has the Monitorly agent. <a href="/agents">
                        Install one first.
                      </a>
                    </Callout>
                  {:else if locations.length > 1 || agentOnly}
                    <PickList label="Locations" items={locations} bind:selected={draft.settings.locations} />
                  {:else}
                    <p class="muted">
                      Main server. <a href="/agents">Add an agent</a> to check from other places too.
                    </p>
                  {/if}
                </Field>
                {#if draft.settings.locations.length > 1}
                  <Field label="Report down when">
                    <Select
                      bind:value={draft.settings.quorum}
                      options={[
                        { value: "any", label: "any location fails" },
                        { value: "majority", label: "most locations fail" },
                        { value: "all", label: "all locations fail" },
                      ]}
                    />
                  </Field>
                {/if}
              </section>
            {/if}

            <section>
              <h2 class="more">More settings</h2>
              {#if !passive}
                <Disclosure
                  label="Timeouts and retries"
                  hint="{draft.settings.timeout_ms / 1000} s timeout, {draft.settings.retries} {draft.settings
                    .retries === 1
                    ? 'retry'
                    : 'retries'}, down after {draft.settings.failure_threshold} failed {draft.settings
                    .failure_threshold === 1
                    ? 'check'
                    : 'checks'}"
                >
                  <div class="form-grid">
                    <Field label="Timeout" error={errors.timeout_ms}>
                      <Input
                        type="number"
                        min="0.1"
                        step="any"
                        suffix="seconds"
                        bind:value={
                          () => (draft ? draft.settings.timeout_ms / 1000 : 0),
                          (v) => draft && (draft.settings.timeout_ms = Math.round(Number(v) * 1000))
                        }
                      />
                    </Field>
                    <Field label="Degraded above" optional error={errors.latency_warn_ms}>
                      <Input
                        type="number"
                        min="1"
                        suffix="ms"
                        bind:value={
                          () => draft?.settings.latency_warn_ms ?? null,
                          (v) => draft && (draft.settings.latency_warn_ms = v === null ? null : Number(v))
                        }
                      />
                    </Field>
                    <Field
                      label="Retries"
                      help="Immediate re-checks before a check counts as failed."
                      error={errors.retries}
                    >
                      <Input
                        type="number"
                        min="0"
                        max="10"
                        bind:value={
                          () => draft?.settings.retries ?? 0,
                          (v) => draft && (draft.settings.retries = Number(v))
                        }
                      />
                    </Field>
                    <Field label="Wait between retries">
                      <Input
                        type="number"
                        min="0"
                        suffix="seconds"
                        bind:value={
                          () => draft?.settings.retry_interval_secs ?? 0,
                          (v) => draft && (draft.settings.retry_interval_secs = Number(v))
                        }
                      />
                    </Field>
                    <Field label="Failed checks until down" error={errors.failure_threshold}>
                      <Input
                        type="number"
                        min="1"
                        bind:value={
                          () => draft?.settings.failure_threshold ?? 1,
                          (v) => draft && (draft.settings.failure_threshold = Number(v))
                        }
                      />
                    </Field>
                    <Field label="Good checks until up again" error={errors.recovery_threshold}>
                      <Input
                        type="number"
                        min="1"
                        bind:value={
                          () => draft?.settings.recovery_threshold ?? 1,
                          (v) => draft && (draft.settings.recovery_threshold = Number(v))
                        }
                      />
                    </Field>
                  </div>
                </Disclosure>
                <Disclosure
                  label="Active hours"
                  hint={draft.settings.schedule.length
                    ? `${draft.settings.schedule.length} time windows`
                    : "always"}
                  open={draft.settings.schedule.length > 0}
                >
                  <p class="muted">Checks run only inside these windows. Without any, they always run.</p>
                  <WindowsEditor bind:windows={draft.settings.schedule} />
                  {#if draft.settings.schedule.length}
                    <Field label="Time zone">
                      <TimezoneSelect bind:value={draft.settings.schedule_timezone} />
                    </Field>
                  {/if}
                </Disclosure>
              {/if}
              <Disclosure
                label="Dependencies and incidents"
                hint={draft.settings.depends_on.length
                  ? `depends on ${draft.settings.depends_on.length}`
                  : ""}
                open={draft.settings.depends_on.length > 0}
              >
                <Field
                  label="Depends on"
                  group
                  help="While one of these is down, this monitor sends no alerts."
                >
                  <PickList
                    label="Monitors"
                    items={data.monitors
                      .filter((m) => m.id !== id)
                      .map((m) => ({ id: m.id, label: m.name, hint: target(m.spec) }))}
                    bind:selected={draft.settings.depends_on}
                    empty="There are no other monitors yet."
                  />
                </Field>
                <Field label="Open an incident when it goes down">
                  <Select
                    options={[
                      {
                        value: "null",
                        label: `As in the organisation settings (${session.org?.settings.auto_incidents ? "yes" : "no"})`,
                      },
                      { value: "true", label: "Yes" },
                      { value: "false", label: "No" },
                    ]}
                    value={String(draft.settings.auto_incidents)}
                    onchange={(v) =>
                      draft && (draft.settings.auto_incidents = v === "null" ? null : v === "true")}
                  />
                </Field>
              </Disclosure>
              <Disclosure
                label="Provider"
                hint={draft.settings.provider_links
                  .map((l) => data.providers.find((p) => p.id === l.provider_id)?.name ?? l.provider_id)
                  .join(", ")}
                open={draft.settings.provider_links.length > 0}
              >
                <p class="muted">
                  Link the company that hosts this service. Its announcements then appear next to your
                  outages. They never change the status.
                </p>
                {#each draft.settings.provider_links as link, i (link.provider_id)}
                  <div class="link">
                    <div class="grow stack tight">
                      <strong>
                        {data.providers.find((p) => p.id === link.provider_id)?.name ?? link.provider_id}
                      </strong>
                      <TagInput
                        label="Components or regions"
                        bind:values={link.components}
                        placeholder="All components and regions, or for example FSN1"
                      />
                    </div>
                    <Button
                      size="sm"
                      variant="ghost"
                      onclick={() =>
                        draft &&
                        (draft.settings.provider_links = draft.settings.provider_links.filter(
                          (_, k) => k !== i,
                        ))}
                    >
                      Unlink
                    </Button>
                  </div>
                {/each}
                <div class="row wrap">
                  {#if hostOf(draft.spec)}
                    <Button icon="search" loading={detector.busy} onclick={detect}>
                      Detect from the address
                    </Button>
                  {/if}
                  <div class="add-provider">
                    <Select
                      aria-label="Link a provider"
                      value=""
                      options={[
                        { value: "", label: "Choose a provider" },
                        ...data.providers
                          .filter((p) => !draft?.settings.provider_links.some((l) => l.provider_id === p.id))
                          .map((p) => ({ value: p.id, label: p.name })),
                      ]}
                      onchange={(v) =>
                        v &&
                        draft &&
                        (draft.settings.provider_links = [
                          ...draft.settings.provider_links,
                          { provider_id: v, components: [] },
                        ])}
                    />
                  </div>
                </div>
                {#if detected}<p class="muted small" role="status">{detected.evidence}</p>{/if}
              </Disclosure>
              {#if session.can("org:write") && !passive && !agentOnly}
                <Disclosure
                  label="Network access"
                  hint={draft.settings.allow_private ? "private addresses allowed" : ""}
                  open={draft.settings.allow_private}
                >
                  <Checkbox
                    bind:checked={draft.settings.allow_private}
                    label="Allow private and loopback addresses"
                    help="Needed for targets such as 10.0.0.5 or localhost. The instance settings must permit it as well."
                  />
                </Disclosure>
              {/if}
            </section>
          </div>

          <aside>
            <div class="sticky">
              {#if !passive}
                <div class="test">
                  <Button icon="play" loading={tester.busy} onclick={test} full>Test now</Button>
                  {#if outcome}
                    <OutcomeView {outcome} />
                  {:else}
                    <p class="muted small">Runs the check once with these settings. Nothing is saved.</p>
                  {/if}
                </div>
              {:else if !id}
                <p class="muted small">
                  After saving you get a token and ready-made commands for your job. The monitor stays pending
                  until the first heartbeat arrives.
                </p>
              {/if}
              <Switch
                label="Active"
                help={passive ? undefined : `Every ${interval(draft.settings.interval_secs || 0)}`}
                bind:checked={draft.enabled}
              />
              <div class="save">
                <Button type="submit" variant="primary" loading={form.busy} full>
                  {id ? "Save changes" : "Create monitor"}
                </Button>
                <Button variant="ghost" full href={id ? `/monitors/${id}` : "/monitors"}>Cancel</Button>
              </div>
            </div>
          </aside>
        </form>
      {/if}
    {/snippet}
  </Loadable>
{/if}

<style>
  .more {
    margin-bottom: var(--sp-2);
  }
  .filter {
    max-width: 320px;
  }
  .kinds {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    column-gap: var(--sp-6);
    margin-top: var(--sp-2);
    border-top: 1px solid var(--border);
  }
  .kinds button {
    display: grid;
    align-content: start;
    width: calc(100% + 16px);
    height: 100%;
    padding: 11px 8px 12px;
    margin: 0 -8px;
    border: 0;
    border-bottom: 1px solid var(--border);
    background: none;
    text-align: left;
    cursor: pointer;
  }
  .kinds button:hover {
    background: var(--bg);
  }
  .kinds strong {
    font-weight: 600;
  }
  .kinds span {
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 700px) 270px;
    gap: var(--sp-7);
  }
  .sticky {
    position: sticky;
    top: var(--sp-5);
    display: grid;
    gap: var(--sp-4);
  }
  .test {
    display: grid;
    gap: var(--sp-3);
    padding-bottom: var(--sp-4);
    border-bottom: 1px solid var(--border);
  }
  .save {
    display: grid;
    gap: var(--sp-2);
  }
  .link {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
  }
  .add-provider {
    width: 220px;
  }
  @media (max-width: 1160px) {
    .layout {
      grid-template-columns: minmax(0, 720px);
      gap: var(--sp-5);
    }
  }
</style>
