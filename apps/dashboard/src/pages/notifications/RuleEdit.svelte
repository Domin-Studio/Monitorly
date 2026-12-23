<script lang="ts">
  import DurationInput from "../../components/DurationInput.svelte";
  import EventPicker from "../../components/EventPicker.svelte";
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import ScopePicker from "../../components/ScopePicker.svelte";
  import Section from "../../components/Section.svelte";
  import TimezoneSelect from "../../components/TimezoneSelect.svelte";
  import WindowsEditor from "../../components/WindowsEditor.svelte";
  import { all, api } from "../../lib/api";
  import { unsavedGuard } from "../../lib/dirty.svelte";
  import { Form, required } from "../../lib/form.svelte";
  import { timezone } from "../../lib/format";
  import { go, route } from "../../lib/location.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { defaultRule } from "../../lib/rules";
  import { session } from "../../lib/session.svelte";
  import type {
    Monitor,
    MonitorGroup,
    NotificationChannel,
    NotificationRule,
    RuleConfig,
  } from "../../lib/types";
  import {
    Button,
    Callout,
    confirm,
    Field,
    IconButton,
    Input,
    PickList,
    Segmented,
    Switch,
    toast,
  } from "../../ui";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const isNew = $derived(id === "new");
  const base = session.base;
  const readOnly = $derived(!session.can("notifications:write"));
  let name = $state("");
  let config = $state<RuleConfig>(defaultRule());
  const form = new Form();
  const guard = unsavedGuard(() => [name, config]);

  const source = new Resource(async () => {
    const [channels, monitors, groups, rules] = await Promise.all([
      all<NotificationChannel>(`${base}/channels`),
      all<Monitor>(`${base}/monitors`),
      all<MonitorGroup>(`${base}/groups`),
      isNew ? [] : all<NotificationRule>(`${base}/rules`),
    ]);
    if (isNew) {
      const preset = route.query.get("monitor");
      const next = defaultRule();
      const found = monitors.find((m) => m.id === preset);
      if (found) {
        next.scope = { kind: "monitors", values: [found.id] };
        name = found.name;
      }
      if (channels.length === 1) next.steps[0].channel_ids = [channels[0].id];
      config = next;
    } else {
      const rule = rules.find((r) => r.id === id);
      if (!rule) throw new Error("This rule does not exist or was deleted.");
      name = rule.name;
      config = structuredClone(rule.config);
    }
    guard.reset();
    return { channels, monitors, groups };
  });

  async function save() {
    // The server expects the steps in the order in which they happen.
    config.steps = [...config.steps].sort((a, b) => a.delay_secs - b.delay_secs);
    const body = { name: name.trim(), config: $state.snapshot(config) };
    const scope = config.scope;
    await form.submit(
      async () => {
        await (isNew
          ? api.post(`${base}/rules`, { ...body, enabled: true })
          : api.patch(`${base}/rules/${id}`, body));
        guard.release();
        toast.success(isNew ? "Rule created." : "Rule saved.");
        await go("/notifications/rules");
      },
      {
        name: required(name, "Enter a name."),
        scope: scope.kind !== "everything" && !scope.values.length && "Select at least one entry.",
        events: !config.events.length && "Select at least one event.",
        steps: config.steps.some((s) => !s.channel_ids.length) && "Every step needs at least one channel.",
        quiet_hours:
          config.quiet_hours !== null &&
          !config.quiet_hours.windows.length &&
          "Add a time window or turn quiet hours off.",
      },
    );
    const first = Object.keys(form.errors)[0];
    if (first) document.getElementById(`rule-${first}`)?.scrollIntoView({ block: "center" });
  }
  async function remove() {
    if (
      !(await confirm({
        title: `Delete ${name}?`,
        message: "Its channels stay. Events of this rule are no longer sent.",
        confirmLabel: "Delete rule",
        danger: true,
      }))
    )
      return;
    try {
      await api.delete(`${base}/rules/${id}`);
      guard.release();
      await go("/notifications/rules");
    } catch (error) {
      toast.error(error);
    }
  }
</script>

<PageHeader
  title={isNew ? "Create rule" : name || "Rule"}
  parent={{ label: "Notification rules", href: "/notifications/rules" }}
>
  {#snippet actions()}{#if !isNew && !readOnly && source.data}<Button
        variant="danger"
        icon="trash"
        onclick={remove}
      >
        Delete
      </Button>{/if}{/snippet}
</PageHeader>

<Loadable {source} what="the rule">
  {#snippet children({ channels, monitors, groups })}
    {#if !channels.length}
      <div class="notice">
        <Callout tone="warning" title="There is no channel yet">
          A rule needs a place to send to.
          {#snippet action()}<Button size="sm" href="/notifications">Create a channel first</Button>{/snippet}
        </Callout>
      </div>
    {/if}
    <form novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
      <Section
        split
        title="What to watch"
        description="An event is sent when it is ticked here and concerns the selected monitors."
      >
        <div class="stack loose">
          <Field label="Name" error={form.errors.name}>
            <Input bind:value={name} disabled={readOnly} placeholder="Production alerts" />
          </Field>
          <div id="rule-scope">
            <ScopePicker
              bind:scope={config.scope}
              {monitors}
              {groups}
              error={form.errors.scope}
              disabled={readOnly}
            />
          </div>
          <div id="rule-events">
            <EventPicker bind:events={config.events} error={form.errors.events} disabled={readOnly} />
          </div>
          <Field label="Lowest severity" group>
            <Segmented
              label="Lowest severity"
              disabled={readOnly}
              bind:value={config.min_severity}
              options={[
                { value: "info", label: "All" },
                { value: "warning", label: "Warning" },
                { value: "critical", label: "Critical" },
              ]}
            />
          </Field>
        </div>
      </Section>

      <Section
        split
        title="Who is told, and when"
        description="Later steps only happen while the problem lasts and nobody has acknowledged its incident."
      >
        <div class="stack" id="rule-steps">
          {#each config.steps as step, i (i)}
            <div class="step">
              <div class="row">
                <span class="grow delay">
                  {#if i === 0 && !step.delay_secs && config.steps.length === 1}<strong>At once</strong>
                  {:else}<strong>After</strong><span class="input">
                      <DurationInput
                        label="Delay of step {i + 1}"
                        bind:value={() => step.delay_secs, (v) => (step.delay_secs = v ?? 0)}
                        units={["minutes", "hours"]}
                        disabled={readOnly}
                      />
                    </span>{/if}
                </span>
                {#if config.steps.length > 1 && !readOnly}<IconButton
                    icon="trash"
                    label="Remove step {i + 1}"
                    onclick={() => (config.steps = config.steps.filter((_, k) => k !== i))}
                  />{/if}
              </div>
              <PickList
                label="Channels of step {i + 1}"
                items={channels.map((c) => ({
                  id: c.id,
                  label: c.name,
                  hint: c.enabled ? c.kind : `${c.kind}, turned off`,
                }))}
                bind:selected={step.channel_ids}
                disabled={readOnly}
                maxHeight={170}
                empty="There are no channels yet."
              />
            </div>
          {/each}
          {#if form.errors.steps}<p class="error" role="alert">{form.errors.steps}</p>{/if}
          {#if !readOnly && config.steps.length < 10}
            <div>
              <Button
                size="sm"
                icon="plus"
                onclick={() =>
                  config.steps.push({
                    delay_secs: (config.steps.at(-1)?.delay_secs ?? 0) + 600,
                    channel_ids: [],
                  })}
              >
                Add escalation step
              </Button>
            </div>
          {/if}
          <Switch
            label="Tell the same people when it is over"
            bind:checked={config.notify_recovery}
            disabled={readOnly}
          />
        </div>
      </Section>

      <Section split title="Limits" description="Keep the number of messages bearable.">
        <div class="stack loose">
          <div class="form-grid">
            <Field
              label="Remind every"
              optional
              help="Repeats the last step while the problem lasts."
              error={form.errors.repeat_secs}
            >
              <DurationInput
                bind:value={() => config.repeat_secs || null, (v) => (config.repeat_secs = v ?? 0)}
                units={["minutes", "hours"]}
                placeholder="Never"
                disabled={readOnly}
              />
            </Field>
            <Field
              label="Collect events for"
              optional
              help="Events within this time arrive as one message. Up to 1 hour."
              error={form.errors.group_secs}
            >
              <DurationInput
                bind:value={() => config.group_secs || null, (v) => (config.group_secs = v ?? 0)}
                units={["seconds", "minutes"]}
                placeholder="Not collected"
                disabled={readOnly}
              />
            </Field>
          </div>
          <div class="stack" id="rule-quiet_hours">
            <Switch
              label="Quiet hours"
              help="Messages wait until the quiet time is over."
              disabled={readOnly}
              checked={config.quiet_hours !== null}
              onchange={(on) =>
                (config.quiet_hours = on
                  ? {
                      windows: [{ days: [1, 2, 3, 4, 5, 6, 7], start: "22:00", end: "07:00" }],
                      timezone: timezone(),
                      allow_critical: true,
                    }
                  : null)}
            />
            {#if config.quiet_hours}
              <WindowsEditor bind:windows={config.quiet_hours.windows} disabled={readOnly} />
              {#if form.errors.quiet_hours}<p class="error" role="alert">{form.errors.quiet_hours}</p>{/if}
              <Field label="Time zone" error={form.errors.timezone}>
                <TimezoneSelect bind:value={config.quiet_hours.timezone} disabled={readOnly} />
              </Field>
              <Switch
                label="Send critical events anyway"
                bind:checked={config.quiet_hours.allow_critical}
                disabled={readOnly}
              />
            {/if}
          </div>
        </div>
      </Section>

      {#if !readOnly}
        <div class="row save">
          <Button type="submit" variant="primary" loading={form.busy}>
            {isNew ? "Create rule" : "Save rule"}
          </Button>
          <Button href="/notifications/rules">Cancel</Button>
        </div>
      {/if}
    </form>
  {/snippet}
</Loadable>

<style>
  .notice {
    margin-bottom: var(--sp-5);
  }
  .step {
    display: grid;
    gap: var(--sp-2);
  }
  .delay {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: var(--control-h);
  }
  .delay strong {
    font-weight: 550;
  }
  .input {
    width: 200px;
  }
  .error {
    color: var(--down-text);
    font-size: var(--fs-sm);
  }
  .save {
    padding-top: var(--sp-4);
    border-top: 1px solid var(--border);
  }
</style>
