<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import OneTimeSecret from "../../components/OneTimeSecret.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { all, api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { date, plural } from "../../lib/format";
  import { scopeLabel, SCOPES } from "../../lib/permissions";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { ApiToken } from "../../lib/types";
  import {
    Badge,
    Button,
    confirm,
    Dialog,
    EmptyState,
    Field,
    Input,
    PickList,
    Select,
    Table,
    toast,
  } from "../../ui";

  const base = `${session.base}/api-tokens`;
  const list = new Resource(() => all<ApiToken>(base));
  let open = $state(false);
  let name = $state("");
  let scopes = $state<string[]>([]);
  let days = $state("90");
  let token = $state<string>();
  const form = new Form();
  function start() {
    name = "";
    scopes = [];
    days = "90";
    token = undefined;
    form.errors = {};
    open = true;
  }
  const create = () =>
    form.submit(
      async () => {
        const expires_at = Number(days) ? Date.now() + Number(days) * 86_400_000 : null;
        token = (
          await api.post<{ token: string }>(base, {
            name: name.trim(),
            scopes: $state.snapshot(scopes),
            expires_at,
          })
        ).token;
        void list.refetch();
      },
      { name: required(name, "Enter a name."), scopes: !scopes.length && "Select at least one permission." },
    );
  async function remove(t: ApiToken) {
    if (
      !(await confirm({
        title: `Delete ${t.name}?`,
        message: "Programs that use this token lose access at once.",
        confirmLabel: "Delete token",
        danger: true,
      }))
    )
      return;
    await api.delete(`${base}/${t.id}`).catch(toast.error);
    void list.refetch();
  }
</script>

<Section
  title="API tokens"
  description="Let scripts and other programs use the API of {session.org
    ?.name}. A token never allows more than your own role."
>
  {#snippet actions()}<Button variant="primary" icon="plus" onclick={start}>Create token</Button>{/snippet}
  <Loadable source={list} what="API tokens" rows={3}>
    {#snippet children(tokens)}
      {#if tokens.length}
        <Table caption="API tokens">
          {#snippet head()}<tr>
              <th>Name</th><th class="md">Permissions</th><th class="lg">Created by</th><th>Last used</th><th
                class="md"
              >
                Expires
              </th><th></th>
            </tr>{/snippet}
          {#each tokens as t (t.id)}
            <tr>
              <td>
                <span class="name">{t.name}</span>
                <div class="small muted"><code>{t.prefix}…</code></div>
              </td>
              <td class="md" title={t.scopes.map(scopeLabel).join("\n")}>
                {t.scopes.length === 1 ? scopeLabel(t.scopes[0]) : plural(t.scopes.length, "permission")}
              </td>
              <td class="lg muted">{t.created_by}</td>
              <td><TimeAgo at={t.last_used_at} /></td>
              <td class="md">
                {#if !t.expires_at}Never{:else if t.expires_at < Date.now()}<Badge tone="down">
                    Expired
                  </Badge>{:else}{date(t.expires_at)}{/if}
              </td>
              <td class="actions">
                <Button size="sm" variant="ghost" onclick={() => remove(t)}>Delete</Button>
              </td>
            </tr>
          {/each}
        </Table>
      {:else}<EmptyState
          compact
          title="No API tokens"
          text="Create one to manage monitors from a script or a deployment pipeline."
        />{/if}
    {/snippet}
  </Loadable>
</Section>

<Dialog
  bind:open
  title={token ? "API token created" : "Create API token"}
  persistent={Boolean(token)}
  onsubmit={token ? () => (open = false) : create}
>
  {#if token}
    <OneTimeSecret label={name} value={token} />
  {:else}
    <div class="stack">
      <Field label="Name" error={form.errors.name}>
        <Input bind:value={name} placeholder="Deployment pipeline" autofocus />
      </Field>
      <Field label="Expires" error={form.errors.expires_at}>
        <Select
          bind:value={days}
          options={[
            { value: "30", label: "In 30 days" },
            { value: "90", label: "In 90 days" },
            { value: "365", label: "In 1 year" },
            { value: "0", label: "Never" },
          ]}
        />
      </Field>
      <Field label="Permissions" group error={form.errors.scopes}>
        <PickList
          label="Permissions"
          items={SCOPES.filter((s) => session.can(s)).map((s) => ({ id: s, label: scopeLabel(s) }))}
          bind:selected={scopes}
          maxHeight={260}
        />
      </Field>
    </div>
  {/if}
  {#snippet footer()}
    {#if token}<Button type="submit" variant="primary">I have stored the token</Button>
    {:else}<Button onclick={() => (open = false)}>Cancel</Button><Button
        type="submit"
        variant="primary"
        loading={form.busy}
      >
        Create token
      </Button>{/if}
  {/snippet}
</Dialog>

<style>
  .name {
    font-weight: 550;
  }
</style>
