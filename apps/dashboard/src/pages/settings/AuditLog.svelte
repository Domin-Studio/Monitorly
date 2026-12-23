<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import Section from "../../components/Section.svelte";
  import { describeAction } from "../../lib/audit";
  import { dateTime } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { session } from "../../lib/session.svelte";
  import type { AuditEntry } from "../../lib/types";
  import { Input, Select } from "../../ui";

  let area = $state("");
  let text = $state("");
  let actor = $state("");
  $effect(() => {
    const value = text;
    const timer = setTimeout(() => (actor = value.trim()), 300);
    return () => clearTimeout(timer);
  });
  const list = new PagedList<AuditEntry>(() => ({
    path: `${session.base}/audit-log`,
    query: { action: area, actor },
  }));
  const areas = [
    ["monitor.", "Monitors"],
    ["incident.", "Incidents"],
    ["maintenance.", "Maintenance"],
    ["status_page.", "Status pages"],
    ["agent.", "Agents"],
    ["channel.", "Channels"],
    ["rule.", "Rules"],
    ["automation.", "Automations"],
    ["secret.", "Secrets"],
    ["member.", "Members"],
    ["api_token.", "API tokens"],
    ["organisation.", "Organisation"],
  ];
  const details = (e: AuditEntry) =>
    e.details && typeof e.details === "object" && !Array.isArray(e.details)
      ? Object.entries(e.details)
          .map(([k, v]) => `${k.replaceAll("_", " ")}: ${typeof v === "object" ? JSON.stringify(v) : v}`)
          .join(", ")
      : "";
</script>

<Section title="Audit log" description="Who changed what in {session.org?.name}.">
  <div class="stack">
    <div class="row wrap">
      <div class="search">
        <Input
          type="search"
          icon="search"
          placeholder="Person"
          aria-label="Filter by person"
          bind:value={text}
        />
      </div>
      <div class="area">
        <Select
          aria-label="Area"
          bind:value={area}
          options={[{ value: "", label: "All areas" }, ...areas.map(([value, label]) => ({ value, label }))]}
        />
      </div>
    </div>
    <PagedTable
      {list}
      caption="Audit log"
      what="the audit log"
      emptyTitle={area || actor ? "No entry matches" : "Nothing recorded yet"}
    >
      {#snippet head()}<tr>
          <th>Time</th><th>Person</th><th>Action</th><th class="lg">Object</th><th class="lg">Address</th>
        </tr>{/snippet}
      {#snippet row(e)}
        <tr>
          <td class="min num">{dateTime(e.at)}</td>
          <td class="wrap">{e.actor}</td>
          <td>
            {describeAction(e.action)}{#if details(e)}<div class="small muted wrap">{details(e)}</div>{/if}
          </td>
          <td class="lg wrap"><code>{e.target}</code></td>
          <td class="lg num">{e.ip}</td>
        </tr>
      {/snippet}
    </PagedTable>
  </div>
</Section>

<style>
  .search {
    flex: 0 1 240px;
  }
  .area {
    width: 180px;
  }
  .wrap {
    overflow-wrap: anywhere;
  }
</style>
