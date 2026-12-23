<script lang="ts">
  import Section from "../../components/Section.svelte";
  import { api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Organisation } from "../../lib/types";
  import { Button, confirm, Field, Input, toast } from "../../ui";

  const org = session.org as Organisation;
  const readOnly = !session.can("org:write");
  const fields = [
    {
      key: "raw_retention_days",
      label: "Single results",
      help: "Every check with its message, and the load of agents.",
    },
    {
      key: "hourly_retention_days",
      label: "Hourly averages",
      help: "Used for charts of weeks and months. Received heartbeats are kept equally long.",
    },
    {
      key: "daily_retention_days",
      label: "Daily figures",
      help: "Used for uptime over long periods. Outages are kept equally long.",
    },
  ] as const;
  let days = $state(
    Object.fromEntries(fields.map((f) => [f.key, org.settings[f.key]])) as Record<
      (typeof fields)[number]["key"],
      number
    >,
  );
  const form = new Form();
  async function save() {
    const current = session.org?.settings ?? org.settings;
    const problems = Object.fromEntries(
      fields.map((f) => [
        f.key,
        (!Number.isInteger(days[f.key]) || days[f.key] < 1 || days[f.key] > 3650) &&
          "Enter a number of days between 1 and 3650.",
      ]),
    );
    const shorter =
      !Object.values(problems).some(Boolean) && fields.some((f) => days[f.key] < current[f.key]);
    if (
      shorter &&
      !(await confirm({
        title: "Shorten the retention?",
        message: "Older data is deleted with the next clean-up and cannot be restored.",
        confirmLabel: "Shorten and delete",
        danger: true,
      }))
    )
      return;
    if (
      await form.submit(
        async () =>
          session.updateOrg(await api.patch<Organisation>(session.base, { settings: $state.snapshot(days) })),
        problems,
      )
    )
      toast.success("Retention saved.");
  }
</script>

<Section
  split
  title="Data retention"
  description="How long measurements are kept. Incidents stay until someone deletes them."
>
  <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
    {#each fields as f (f.key)}
      <Field label={f.label} help={f.help} error={form.errors[f.key]}>
        <Input
          type="number"
          min="1"
          max="3650"
          suffix="days"
          disabled={readOnly}
          bind:value={() => days[f.key], (v) => (days[f.key] = Number(v))}
        />
      </Field>
    {/each}
    {#if !readOnly}<div>
        <Button type="submit" variant="primary" loading={form.busy}>Save retention</Button>
      </div>{/if}
  </form>
</Section>
