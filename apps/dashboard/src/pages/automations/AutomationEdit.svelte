<script lang="ts">
  import { tick } from "svelte";
  import DurationInput from "../../components/DurationInput.svelte";
  import EventPicker from "../../components/EventPicker.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PagedTable from "../../components/PagedTable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import { all, api } from "../../lib/api";
  import { opNames, opTakesValue } from "../../lib/assertions";
  import {
    actionNames,
    automationProblems,
    eventFields,
    newAction,
    type ActionKind,
  } from "../../lib/automations";
  import { unsavedGuard } from "../../lib/dirty.svelte";
  import { Form } from "../../lib/form.svelte";
  import { dateTime, timezone } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { go } from "../../lib/location.svelte";
  import { move } from "../../lib/overview";
  import { newCredentials } from "../../lib/fresh.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type {
    AssertionOp,
    Automation,
    AutomationConfig,
    AutomationRun,
    AutomationTrigger,
    Monitor,
    NotificationChannel,
    Plugin,
  } from "../../lib/types";
  import {
    Button,
    CodeBlock,
    confirm,
    Dialog,
    Field,
    IconButton,
    Input,
    Menu,
    Segmented,
    Select,
    StatusDot,
    toast,
  } from "../../ui";
  import ActionFields from "./ActionFields.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const uid = $props.id();
  const isNew = $derived(id === "new");
  const base = `${session.base}/automations`;
  const readOnly = !session.can("automations:write");
  let name = $state("");
  let config = $state<AutomationConfig>({
    trigger: { kind: "event", events: ["monitor.down"] },
    conditions: [],
    actions: [],
    cooldown_secs: 0,
  });
  /** The address of a webhook contains its secret and is shown once, also across the first save. */
  const webhook = $derived(newCredentials.get(id)?.url);
  const form = new Form();
  const guard = unsavedGuard(() => [name, config]);

  const source = new Resource(async (signal) => {
    const [monitors, channels, plugins, automation] = await Promise.all([
      all<Monitor>(`${session.base}/monitors`),
      all<NotificationChannel>(`${session.base}/channels`),
      all<Plugin>("/plugins"),
      isNew ? null : api.get<Automation>(`${base}/${id}`, undefined, { signal }),
    ]);
    if (automation) {
      name = automation.name;
      config = structuredClone(automation.config);
    }
    guard.reset();
    return { monitors, channels, plugins: plugins.filter((p) => p.enabled) };
  });

  function setTrigger(kind: AutomationTrigger["kind"]) {
    config.trigger =
      kind === "event"
        ? { kind, events: ["monitor.down"] }
        : kind === "schedule"
          ? { kind, cron: "0 3 * * *", timezone: timezone() }
          : { kind };
    // Scheduled runs carry no event, so there is nothing to compare.
    if (kind === "schedule") config.conditions = [];
  }

  async function save() {
    const saved = await form.submit(
      async () => {
        const body = { name: name.trim(), config: $state.snapshot(config) };
        const result = isNew
          ? await api.post<{ automation: Automation; webhook_url?: string }>(base, body)
          : await api.patch<{ automation: Automation; webhook_url?: string }>(`${base}/${id}`, body);
        guard.reset();
        toast.success("Automation saved.");
        if (result.webhook_url) newCredentials.set(result.automation.id, { url: result.webhook_url });
        if (isNew) await go(`/settings/automations/${result.automation.id}`, { replace: true, force: true });
      },
      automationProblems(name, $state.snapshot(config)),
    );
    if (!saved) {
      await tick();
      document
        .querySelector("form [role=alert], form [aria-invalid=true]")
        ?.scrollIntoView({ block: "center" });
    }
  }
  async function rotate() {
    const ok = await confirm({
      title: "Create a new address?",
      message: "The current address stops working at once.",
      confirmLabel: "Create new address",
      danger: true,
    });
    if (!ok) return;
    try {
      const { webhook_url: url } = await api.patch<{ webhook_url?: string }>(`${base}/${id}`, {
        rotate_webhook: true,
      });
      newCredentials.set(id, { url });
    } catch (error) {
      toast.error(error);
    }
  }
  const runs = new PagedList<AutomationRun>(() => (isNew ? undefined : { path: `${base}/${id}/runs` }), {
    limit: 20,
    collections: ["automations"],
  });
  async function run() {
    if (
      guard.dirty &&
      !(await confirm({
        title: "Run the saved version?",
        message: "Your changes are not saved yet and are not part of this run.",
        confirmLabel: "Run saved version",
      }))
    )
      return;
    try {
      await api.post(`${base}/${id}/run`);
      toast.success("Started. The result appears in the history.");
      void runs.refetch();
    } catch (error) {
      toast.error(error);
    }
  }
  async function remove() {
    if (
      !(await confirm({
        title: `Delete ${name}?`,
        message: "Its history is deleted too.",
        confirmLabel: "Delete automation",
        danger: true,
      }))
    )
      return;
    try {
      await api.delete(`${base}/${id}`);
      guard.release();
      await go("/settings/automations");
    } catch (error) {
      toast.error(error);
    }
  }
</script>

<PageHeader
  title={isNew ? "Create automation" : name || "Automation"}
  parent={{ label: "Automations", href: "/settings/automations" }}
>
  {#snippet actions()}
    {#if !isNew && !readOnly && source.data}
      <Button icon="play" onclick={run}>Run now</Button>
      <Button variant="danger" icon="trash" onclick={remove}>Delete</Button>
    {/if}
  {/snippet}
</PageHeader>

<Loadable {source} what="the automation">
  {#snippet children(d)}
    <form novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
      <Section split title="Start" description="What sets it off.">
        <div class="stack loose">
          <Field label="Name" error={form.errors.name}>
            <Input bind:value={name} disabled={readOnly} placeholder="Restart the API" />
          </Field>
          <Field label="Runs" group>
            <Segmented
              label="Runs"
              value={config.trigger.kind}
              disabled={readOnly}
              onchange={setTrigger}
              options={[
                { value: "event", label: "On an event" },
                { value: "schedule", label: "At fixed times" },
                { value: "webhook", label: "When called" },
              ]}
            />
          </Field>
          {#if config.trigger.kind === "event"}
            <EventPicker
              bind:events={config.trigger.events}
              error={form.errors.events ?? form.errors.trigger}
              disabled={readOnly}
            />
          {:else if config.trigger.kind === "schedule"}
            <div class="form-grid">
              <Field
                label="Cron expression"
                help="Minute, hour, day, month, weekday. 0 3 * * * is every night at 3."
                error={form.errors.cron}
              >
                <Input mono bind:value={config.trigger.cron} disabled={readOnly} />
              </Field>
              <Field label="Time zone" error={form.errors.timezone}>
                <TimezoneSelect bind:value={config.trigger.timezone} disabled={readOnly} />
              </Field>
            </div>
          {:else}
            <p class="muted">
              {isNew ? "You get the address after saving." : "The address was shown when it was created."} Send
              a POST request to it; a JSON body is available as <code>data</code>.
            </p>
            {#if !isNew && !readOnly}<div>
                <Button size="sm" icon="refresh" onclick={rotate}>Create new address</Button>
              </div>{/if}
          {/if}
        </div>
      </Section>

      {#if config.trigger.kind !== "schedule"}
        <Section split title="Only if" description="All conditions must hold. Without one, it always runs.">
          <div class="stack tight">
            {#each config.conditions as c, i (i)}
              <div class="condition" role="group" aria-label="Condition {i + 1}">
                <Input
                  mono
                  bind:value={c.field}
                  list="{uid}-fields"
                  placeholder="monitor.name"
                  aria-label="Field"
                  disabled={readOnly}
                />
                <Select
                  bind:value={c.op}
                  aria-label="Comparison"
                  disabled={readOnly}
                  options={(Object.entries(opNames) as [AssertionOp, string][]).map(([value, label]) => ({
                    value,
                    label,
                  }))}
                />
                {#if opTakesValue(c.op)}<Input
                    bind:value={c.value}
                    placeholder="Value"
                    aria-label="Value"
                    disabled={readOnly}
                  />{:else}<span></span>{/if}
                <IconButton
                  icon="trash"
                  label="Remove condition {i + 1}"
                  disabled={readOnly}
                  onclick={() => (config.conditions = config.conditions.filter((_, k) => k !== i))}
                />
              </div>
              {#if form.errors[`conditions.${i}`]}<p class="error" role="alert">
                  {form.errors[`conditions.${i}`]}
                </p>{/if}
            {/each}
            <datalist id="{uid}-fields">
              {#each eventFields as f (f.path)}<option value={f.path}>{f.label}</option>{/each}
            </datalist>
            {#if !readOnly}<div>
                <Button
                  size="sm"
                  icon="plus"
                  onclick={() => config.conditions.push({ field: "", op: "equals", value: "" })}
                >
                  Add condition
                </Button>
              </div>{/if}
          </div>
        </Section>
      {/if}

      <Section
        split
        title="Then"
        description={"Steps run in this order. A failed step does not stop the next one. Text may contain values of the event, such as {{event.title}} or {{event.monitor.name}}."}
      >
        <div class="stack">
          <ol>
            {#each config.actions as action, i (i)}
              <li>
                <div class="row title">
                  <h3 class="grow">{i + 1}. {actionNames[action.kind]}</h3>
                  {#if !readOnly}
                    <IconButton
                      size="sm"
                      icon="arrow-up"
                      label="Move step {i + 1} up"
                      disabled={i === 0}
                      onclick={() => (config.actions = move(config.actions, i, i - 1))}
                    />
                    <IconButton
                      size="sm"
                      icon="arrow-down"
                      label="Move step {i + 1} down"
                      disabled={i === config.actions.length - 1}
                      onclick={() => (config.actions = move(config.actions, i, i + 1))}
                    />
                    <IconButton
                      size="sm"
                      icon="trash"
                      label="Remove step {i + 1}"
                      onclick={() => (config.actions = config.actions.filter((_, k) => k !== i))}
                    />
                  {/if}
                </div>
                <ActionFields
                  bind:action={config.actions[i]}
                  at="actions.{i}"
                  errors={form.errors}
                  channels={d.channels}
                  monitors={d.monitors}
                  plugins={d.plugins}
                  disabled={readOnly}
                />
              </li>
            {/each}
          </ol>
          {#if form.errors.actions}<p class="error" role="alert">{form.errors.actions}</p>{/if}
          {#if !readOnly && config.actions.length < 20}
            <div>
              <Menu
                label="Add step"
                placement="bottom-start"
                items={(Object.keys(actionNames) as ActionKind[]).map((kind) => ({
                  label: actionNames[kind],
                  onselect: () => config.actions.push(newAction(kind)),
                }))}
              >
                {#snippet trigger(props)}<Button size="sm" icon="plus" {...props}>Add step</Button>{/snippet}
              </Menu>
            </div>
          {/if}
          {#if config.trigger.kind === "event"}
            <Field
              label="Wait at least"
              optional
              help="Minimum time between two runs for the same monitor."
              error={form.errors.cooldown_secs}
            >
              <DurationInput
                bind:value={() => config.cooldown_secs || null, (v) => (config.cooldown_secs = v ?? 0)}
                units={["seconds", "minutes", "hours"]}
                placeholder="No limit"
                disabled={readOnly}
              />
            </Field>
          {/if}
        </div>
      </Section>

      {#if !readOnly}
        <div class="row save">
          <Button type="submit" variant="primary" loading={form.busy}>
            {isNew ? "Create automation" : "Save automation"}
          </Button>
          <Button href="/settings/automations">Cancel</Button>
        </div>
      {/if}
    </form>

    {#if !isNew}
      <div class="history">
        <Section title="History">
          <PagedTable list={runs} caption="Runs" what="the history" emptyTitle="Not run yet">
            {#snippet head()}<tr>
                <th>Time</th><th>Result</th><th class="md">Started by</th><th>Steps</th>
              </tr>{/snippet}
            {#snippet row(r)}
              <tr>
                <td class="min num">{dateTime(r.at)}</td>
                <td>
                  <StatusDot status={r.success ? "up" : "down"} label={r.success ? "Done" : "Failed"} />
                </td>
                <td class="md">{r.trigger}</td>
                <td>
                  {#each r.steps as s, i (i)}<div class={{ error: !s.ok }}>
                      {actionNames[s.kind as ActionKind] ?? s.kind}: {s.message}
                    </div>{/each}
                </td>
              </tr>
            {/snippet}
          </PagedTable>
        </Section>
      </div>
    {/if}
  {/snippet}
</Loadable>

<Dialog
  open={webhook !== undefined}
  title="Address of the webhook"
  persistent
  onclose={() => newCredentials.delete(id)}
>
  <div class="stack">
    <p>
      Whoever knows this address can start the automation, so treat it like a password. It is not shown again.
    </p>
    <CodeBlock code={webhook ?? ""} wrap copyLabel="Copy address" />
  </div>
  {#snippet footer()}<Button variant="primary" onclick={() => newCredentials.delete(id)}>
      I have stored the address
    </Button>{/snippet}
</Dialog>

<style>
  .condition {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 1.5fr) minmax(0, 2fr) auto;
    gap: 6px;
  }
  ol {
    display: grid;
  }
  li {
    padding: var(--sp-3) 0 var(--sp-5);
    border-bottom: 1px solid var(--border);
  }
  li:first-child {
    padding-top: 0;
  }
  .title {
    margin-bottom: var(--sp-3);
  }
  .error {
    color: var(--down-text);
    font-size: var(--fs-sm);
  }
  .save {
    padding-top: var(--sp-4);
    border-top: 1px solid var(--border);
  }
  .history {
    padding-top: var(--sp-7);
  }
  @media (max-width: 640px) {
    .condition {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .condition > :global(:nth-child(2)),
    .condition > :global(:nth-child(3)) {
      grid-column: 1;
    }
    .condition > :global(:nth-child(4)) {
      grid-area: 1 / 2;
    }
  }
</style>
