<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { actionNames, describeTrigger } from "../../lib/automations";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Automation } from "../../lib/types";
  import { Button, EmptyState, Switch, Table, toast } from "../../ui";

  const base = `${session.base}/automations`;
  const canWrite = session.can("automations:write");
  const list = new Resource(() => all<Automation>(base), { collections: ["automations"] });
  async function toggle(a: Automation, enabled: boolean) {
    await api.patch(`${base}/${a.id}`, { enabled }).catch(toast.error);
    void list.refetch();
  }
</script>

<Section
  title="Automations"
  description="Do something by itself when an event happens, at fixed times or when another system calls."
>
  {#snippet actions()}{#if canWrite}<Button variant="primary" icon="plus" href="/settings/automations/new">
        Create automation
      </Button>{/if}{/snippet}
  <Loadable source={list} what="automations">
    {#snippet children(items)}
      {#if items.length}
        <Table caption="Automations">
          {#snippet head()}<tr>
              <th>Name</th><th class="md">Starts</th><th class="lg">Steps</th><th class="md">Last run</th><th
                class="min"
              >
                Active
              </th>
            </tr>{/snippet}
          {#each items as a (a.id)}
            <tr>
              <td><a class="name" href="/settings/automations/{a.id}">{a.name}</a></td>
              <td class="md muted">{describeTrigger(a.config.trigger)}</td>
              <td class="lg muted">{a.config.actions.map((x) => actionNames[x.kind]).join(", ")}</td>
              <td class="md min"><TimeAgo at={a.last_run_at} /></td>
              <td class="min">
                <Switch
                  hideLabel
                  label="{a.name} is active"
                  checked={a.enabled}
                  disabled={!canWrite}
                  onchange={(on) => toggle(a, on)}
                />
              </td>
            </tr>
          {/each}
        </Table>
      {:else}
        <EmptyState
          compact
          title="No automations yet"
          text="For example: restart a service when its monitor goes down, or pause monitors during a deployment."
        />
      {/if}
    {/snippet}
  </Loadable>
</Section>

<style>
  .name {
    color: var(--text);
    font-weight: 550;
  }
</style>
