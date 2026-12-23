<script lang="ts">
  import { onMount } from "svelte";
  import { all } from "../../lib/api";
  import { target } from "../../lib/monitors";
  import { session } from "../../lib/session.svelte";
  import type { Monitor, StatusPage } from "../../lib/types";
  import { Field, PickList, toast, type PickItem } from "../../ui";

  interface Props {
    monitors: string[];
    pages: string[];
    errors?: Record<string, string>;
  }
  let { monitors = $bindable(), pages = $bindable(), errors = {} }: Props = $props();
  let monitorItems = $state.raw<PickItem[]>([]);
  let pageItems = $state.raw<PickItem[]>([]);
  onMount(async () => {
    try {
      const [m, p] = await Promise.all([
        all<Monitor>(`${session.base}/monitors`),
        all<StatusPage>(`${session.base}/status-pages`),
      ]);
      monitorItems = m.map((x) => ({ id: x.id, label: x.name, hint: target(x.spec) }));
      pageItems = p.map((x) => ({
        id: x.id,
        label: x.name,
        hint: x.published_version ? undefined : "not published",
      }));
    } catch (error) {
      toast.error(error);
    }
  });
</script>

<Field label="Affected monitors" group optional error={errors.monitor_ids}>
  <PickList label="Monitors" items={monitorItems} bind:selected={monitors} maxHeight={200} />
</Field>
<Field label="Show on status pages" group optional error={errors.status_page_ids}>
  <PickList
    label="Status pages"
    items={pageItems}
    bind:selected={pages}
    maxHeight={160}
    empty="There are no status pages yet."
  />
</Field>
