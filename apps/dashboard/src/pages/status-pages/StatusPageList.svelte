<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { plural } from "../../lib/format";
  import { go } from "../../lib/location.svelte";
  import { target } from "../../lib/monitors";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import { slugify } from "../../lib/slug";
  import type { Monitor, StatusPage } from "../../lib/types";
  import { Badge, Button, Dialog, EmptyState, Field, Input, PickList, Table } from "../../ui";
  import TemplatePicker from "./TemplatePicker.svelte";

  const base = session.base;
  const list = new Resource(() => all<StatusPage>(`${base}/status-pages`), { collections: ["status_pages"] });
  const canWrite = $derived(session.can("status_pages:write"));

  let creating = $state(false);
  let monitors = $state<Monitor[]>([]);
  let name = $state("");
  let slug = $state("");
  let slugTouched = $state(false);
  let template = $state<"classic" | "minimal" | "detailed">("classic");
  let chosen = $state<string[]>([]);
  const form = new Form();
  const effectiveSlug = $derived(slugTouched ? slug : slugify(name));

  async function open() {
    creating = true;
    monitors = await all<Monitor>(`${base}/monitors`).catch(() => []);
  }
  async function create() {
    await form.submit(
      async () => {
        const page = await api.post<StatusPage>(`${base}/status-pages`, {
          name: name.trim(),
          slug: effectiveSlug,
          template,
          monitor_ids: chosen,
        });
        await go(`/status-pages/${page.id}/edit`);
      },
      { name: required(name, "Enter a name."), slug: required(effectiveSlug, "Enter an address.") },
    );
  }
</script>

<PageHeader title="Status pages">
  {#snippet actions()}
    {#if canWrite}<Button variant="primary" icon="plus" onclick={open}>Create status page</Button>{/if}
  {/snippet}
</PageHeader>

<Loadable source={list} what="status pages">
  {#snippet children(pages)}
    {#if pages.length}
      <Table caption="Status pages">
        {#snippet head()}
          <tr>
            <th>Name</th><th class="md">Address</th><th>State</th><th class="right lg">Subscribers</th><th
              class="right lg"
            >
              Published
            </th><th></th>
          </tr>
        {/snippet}
        {#each pages as p (p.id)}
          <tr class="clickable">
            <td><a class="cover name" href="/status-pages/{p.id}">{p.name}</a></td>
            <td class="md muted">
              {p.custom_domain && p.domain_verified ? p.custom_domain : `/status/${p.slug}`}
            </td>
            <td>
              <div class="row wrap">
                {#if p.published_version}<Badge tone="up">Published</Badge>{:else}<Badge>Draft</Badge>{/if}
                {#if p.access === "password"}<Badge>Password</Badge>{:else if p.access === "private"}<Badge>
                    Members only
                  </Badge>{/if}
                {#if p.published_version && p.has_unpublished_changes}<span class="muted small">
                    Unpublished changes
                  </span>{/if}
              </div>
            </td>
            <td class="right lg">{p.subscriber_count}</td>
            <td class="right lg min"><TimeAgo at={p.published_at} never="Not yet" /></td>
            <td class="actions">
              {#if p.published_version}<Button
                  size="sm"
                  variant="ghost"
                  icon="external"
                  href="/status/{p.slug}"
                  target="_blank"
                >
                  View
                </Button>{/if}
              {#if canWrite}<Button size="sm" icon="edit" href="/status-pages/{p.id}/edit">Edit</Button>{/if}
            </td>
          </tr>
        {/each}
      </Table>
    {:else}
      <EmptyState
        art="no-status-pages"
        title="No status pages yet"
        text="Show customers or colleagues what is working. Pages update by themselves, and you design them in a visual editor."
      >
        {#if canWrite}<Button variant="primary" onclick={open}>Create status page</Button>{/if}
      </EmptyState>
    {/if}
  {/snippet}
</Loadable>

<Dialog bind:open={creating} title="Create status page" size="lg" onsubmit={create}>
  <div class="stack">
    <div class="form-grid">
      <Field label="Name" error={form.errors.name}>
        <Input bind:value={name} placeholder="Example status" autofocus />
      </Field>
      <Field label="Address" error={form.errors.slug}>
        <Input
          prefix="/status/"
          mono
          value={effectiveSlug}
          oninput={(event) => ((slug = event.currentTarget.value), (slugTouched = true))}
        />
      </Field>
    </div>
    <Field label="Start from" group><TemplatePicker bind:value={template} /></Field>
    <Field label="Monitors on the page" group help="You can group and rename them in the editor.">
      <PickList
        label="Monitors"
        items={monitors.map((m) => ({ id: m.id, label: m.name, hint: target(m.spec) }))}
        bind:selected={chosen}
        empty="There are no monitors yet. You can add them later."
      />
    </Field>
  </div>
  {#snippet footer()}
    <span class="grow muted small">{chosen.length ? plural(chosen.length, "monitor") : ""}</span>
    <Button onclick={() => (creating = false)}>Cancel</Button>
    <Button type="submit" variant="primary" loading={form.busy}>Create and open editor</Button>
  {/snippet}
</Dialog>

<style>
  .name {
    color: var(--text);
    font-weight: 550;
  }
</style>
