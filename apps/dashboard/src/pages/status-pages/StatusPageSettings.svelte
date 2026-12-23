<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import PagedTable from "../../components/PagedTable.svelte";
  import PageHeader from "../../components/PageHeader.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { api } from "../../lib/api";
  import { Form, required } from "../../lib/form.svelte";
  import { dateTime, plural } from "../../lib/format";
  import { PagedList } from "../../lib/list.svelte";
  import { go } from "../../lib/location.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { StatusPage, StatusPageVersion, Subscriber } from "../../lib/types";
  import {
    Badge,
    Button,
    Callout,
    confirm,
    CopyButton,
    Field,
    Input,
    Select,
    StatusDot,
    Switch,
    toast,
  } from "../../ui";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const base = $derived(`${session.base}/status-pages/${id}`);
  const canWrite = $derived(session.can("status_pages:write"));
  const page = new Resource((signal) => api.get<StatusPage>(base, undefined, { signal }), {
    collections: ["status_pages"],
  });
  const versions = new PagedList<StatusPageVersion>(() => ({ path: `${base}/versions` }), { limit: 10 });
  const subscribers = new PagedList<Subscriber>(() => ({ path: `${base}/subscribers` }), { limit: 25 });

  let draft = $state<{
    name: string;
    slug: string;
    access: StatusPage["access"];
    password: string;
    indexable: boolean;
  }>();
  let domain = $state("");
  let verification = $state<{ verified: boolean; message: string }>();
  const form = new Form();
  const domainForm = new Form();
  $effect(() => {
    const p = page.data;
    if (!p || draft) return;
    draft = { name: p.name, slug: p.slug, access: p.access, password: "", indexable: p.indexable };
    domain = p.custom_domain ?? "";
  });

  async function save() {
    const d = draft;
    const p = page.data;
    if (!d || !p) return;
    const done = await form.submit(
      () =>
        api.patch(base, {
          name: d.name.trim(),
          slug: d.slug.trim(),
          access: d.access,
          indexable: d.indexable,
          ...(d.access === "password" && d.password ? { password: d.password } : {}),
        }),
      {
        name: required(d.name, "Enter a name."),
        slug: /^[a-z0-9]+(-[a-z0-9]+)*$/.test(d.slug.trim())
          ? undefined
          : "Use lower-case letters, digits and single hyphens.",
        password:
          d.access === "password" &&
          p.access !== "password" &&
          !d.password &&
          "Choose a password for visitors.",
      },
    );
    if (done) {
      d.password = "";
      toast.success("Settings saved.");
      void page.refetch();
    }
  }
  async function saveDomain(value: string | null) {
    verification = undefined;
    if (await domainForm.submit(() => api.patch(base, { custom_domain: value }))) {
      domain = value ?? "";
      toast.success(value ? "Domain saved. Add the DNS records, then verify it." : "Custom domain removed.");
      void page.refetch();
    }
  }
  const verify = () =>
    domainForm.submit(async () => {
      verification = await api.post(`${base}/verify-domain`);
      void page.refetch();
    });

  async function act(
    options: Parameters<typeof confirm>[0] | null,
    action: () => Promise<unknown>,
    message: string,
  ) {
    if (options && !(await confirm(options))) return;
    try {
      await action();
      toast.success(message);
      await Promise.all([page.refetch(), versions.refetch(), subscribers.refetch()]);
    } catch (error) {
      toast.error(error);
    }
  }
  const publish = () => act(null, () => api.post(`${base}/publish`, { note: "" }), "Published.");
  const unpublish = (p: StatusPage) =>
    act(
      {
        title: `Take ${p.name} offline?`,
        message: "Visitors see “not found” until you publish again. Subscribers are kept.",
        confirmLabel: "Unpublish",
        danger: true,
      },
      () => api.post(`${base}/unpublish`),
      "The page is offline.",
    );
  async function remove(p: StatusPage) {
    const ok = await confirm({
      title: `Delete ${p.name}?`,
      message: `This deletes the page, its versions and ${plural(p.subscriber_count, "subscriber")}. It cannot be undone.`,
      confirmLabel: "Delete status page",
      danger: true,
      typeToConfirm: p.slug,
    });
    if (!ok) return;
    try {
      await api.delete(base);
      await go("/status-pages");
    } catch (error) {
      toast.error(error);
    }
  }
  const url = $derived(
    page.data?.custom_domain && page.data.domain_verified
      ? `https://${page.data.custom_domain}`
      : `${location.origin}/status/${page.data?.slug}`,
  );
</script>

<Loadable source={page} what="the status page">
  {#snippet children(p)}
    <PageHeader title={p.name} parent={{ label: "Status pages", href: "/status-pages" }}>
      {#snippet meta()}
        {#if p.published_version}<Badge tone="up">Published</Badge>{:else}<Badge>Draft</Badge>{/if}
      {/snippet}
      {#snippet actions()}
        {#if p.published_version}<Button icon="external" href="/status/{p.slug}" target="_blank">
            View
          </Button>{/if}
        {#if canWrite}
          {#if p.has_unpublished_changes}<Button onclick={publish}>Publish</Button>{/if}
          <Button variant="primary" icon="edit" href="/status-pages/{id}/edit">Open editor</Button>
        {/if}
      {/snippet}
    </PageHeader>

    <div>
      <Section
        split
        title="Address"
        description={p.published_at
          ? `Version ${p.published_version}, published ${dateTime(p.published_at)}.`
          : "Not published yet. Only you and your team can preview it."}
      >
        <div class="address">
          <a class="mono" href={url} target="_blank" rel="noopener">{url}</a><CopyButton
            text={url}
            label="Copy address"
          />
        </div>
        {#if p.has_unpublished_changes && p.published_version}<p class="muted small">
            The draft has changes that visitors do not see yet.
          </p>{/if}
      </Section>

      {#if draft}
        <Section split title="General" description="Who can open the page and how it is found.">
          <form class="stack" novalidate onsubmit={(event) => (event.preventDefault(), void save())}>
            <div class="form-grid">
              <Field label="Name" error={form.errors.name}>
                <Input bind:value={draft.name} disabled={!canWrite} />
              </Field>
              <Field label="Address" error={form.errors.slug}>
                <Input prefix="/status/" mono bind:value={draft.slug} disabled={!canWrite} />
              </Field>
            </div>
            <Field label="Visitors">
              <Select
                bind:value={draft.access}
                disabled={!canWrite}
                options={[
                  { value: "public", label: "Anyone" },
                  { value: "password", label: "Anyone with the password" },
                  { value: "private", label: "Signed-in members of the organisation" },
                ]}
              />
            </Field>
            {#if draft.access === "password"}
              <Field
                label="Password"
                help={p.access === "password" ? "Leave empty to keep the current one." : undefined}
                error={form.errors.password}
              >
                <Input
                  type="password"
                  bind:value={draft.password}
                  autocomplete="new-password"
                  disabled={!canWrite}
                />
              </Field>
            {/if}
            <Switch
              label="Show in search engines"
              bind:checked={draft.indexable}
              disabled={!canWrite || draft.access !== "public"}
            />
            {#if canWrite}<div>
                <Button type="submit" variant="primary" loading={form.busy}>Save settings</Button>
              </div>{/if}
          </form>
        </Section>
      {/if}

      <Section split title="Custom domain" description="Serve the page from your own address.">
        <div class="stack">
          <form
            class="row end"
            novalidate
            onsubmit={(event) => (event.preventDefault(), void saveDomain(domain.trim() || null))}
          >
            <div class="grow">
              <Field label="Domain" error={domainForm.errors.custom_domain}>
                <Input bind:value={domain} mono placeholder="status.example.com" disabled={!canWrite} />
              </Field>
            </div>
            {#if canWrite && domain.trim() !== (p.custom_domain ?? "")}<Button
                type="submit"
                loading={domainForm.busy}
              >
                Save domain
              </Button>
            {:else if canWrite && p.custom_domain}<Button onclick={() => saveDomain(null)}>
                Remove
              </Button>{/if}
          </form>
          {#if p.custom_domain}
            {#if p.domain_verified}
              <p><StatusDot status="up" label="Verified" /></p>
            {:else}
              <p>
                Create these records at your DNS provider, then verify. Changes can take up to an hour to
                spread.
              </p>
              <div class="records">
                {#each [["CNAME", p.custom_domain, location.hostname], ["TXT", `_monitorly.${p.custom_domain}`, p.domain_token]] as [type, name, value] (type)}
                  <dl>
                    <div>
                      <dt>Type</dt>
                      <dd>{type}</dd>
                    </div>
                    <div>
                      <dt>Name</dt>
                      <dd class="mono">{name}<CopyButton text={name} label="Copy name" /></dd>
                    </div>
                    <div>
                      <dt>Value</dt>
                      <dd class="mono">{value}<CopyButton text={value} label="Copy value" /></dd>
                    </div>
                  </dl>
                {/each}
              </div>
              <p class="muted small">
                Your reverse proxy must accept the domain and hold a certificate for it.
              </p>
              {#if verification && !verification.verified}<Callout tone="warning">
                  {verification.message}
                </Callout>{/if}
              {#if canWrite}<div>
                  <Button loading={domainForm.busy} onclick={verify}>Verify domain</Button>
                </div>{/if}
            {/if}
          {/if}
        </div>
      </Section>

      <Section
        split
        title="Versions"
        description="Every publication is kept. Restoring copies a version into the draft; visitors see it after you publish."
      >
        <PagedTable
          list={versions}
          caption="Published versions"
          what="versions"
          emptyTitle="Nothing published yet"
        >
          {#snippet head()}<tr>
              <th>Version</th><th>Published</th><th class="md">Note</th><th></th>
            </tr>{/snippet}
          {#snippet row(v)}
            <tr>
              <td>
                {v.version}{#if v.version === p.published_version}&nbsp;<Badge tone="up">Live</Badge>{/if}
              </td>
              <td>
                {dateTime(v.created_at)}
                <div class="muted">{v.author}</div>
              </td>
              <td class="md">{v.note || "–"}</td>
              <td class="actions">
                {#if canWrite}
                  <Button
                    size="sm"
                    variant="ghost"
                    onclick={() =>
                      act(
                        {
                          title: `Restore version ${v.version}?`,
                          message: "It replaces the current draft. The live page does not change yet.",
                          confirmLabel: "Restore into draft",
                        },
                        () => api.post(`${base}/versions/${v.version}/restore`),
                        `Version ${v.version} is now the draft.`,
                      )}
                  >
                    Restore
                  </Button>
                {/if}
              </td>
            </tr>
          {/snippet}
        </PagedTable>
      </Section>

      <Section
        split
        title="Subscribers"
        description="People who receive incidents and maintenance from this page by email."
      >
        <PagedTable
          list={subscribers}
          caption="Subscribers"
          what="subscribers"
          emptyTitle="No subscribers"
          emptyText="Add a subscribe form to the page in the editor. New subscribers confirm their address first."
        >
          {#snippet head()}<tr><th>Email</th><th>State</th><th class="md">Since</th><th></th></tr>{/snippet}
          {#snippet row(s)}
            <tr>
              <td class="wrap-any">{s.email}</td>
              <td>{s.confirmed ? "Confirmed" : "Not confirmed"}</td>
              <td class="md"><TimeAgo at={s.created_at} /></td>
              <td class="actions">
                {#if canWrite}<Button
                    size="sm"
                    variant="ghost"
                    onclick={() =>
                      act(
                        {
                          title: "Remove subscriber?",
                          message: `${s.email} no longer receives updates.`,
                          confirmLabel: "Remove",
                          danger: true,
                        },
                        () => api.delete(`${base}/subscribers/${s.id}`),
                        "Subscriber removed.",
                      )}
                  >
                    Remove
                  </Button>{/if}
              </td>
            </tr>
          {/snippet}
        </PagedTable>
      </Section>

      {#if canWrite}
        <Section split title="Take offline or delete">
          <div class="row wrap">
            {#if p.published_version}<Button onclick={() => unpublish(p)}>Unpublish</Button>{/if}
            <Button variant="danger" onclick={() => remove(p)}>Delete status page</Button>
          </div>
        </Section>
      {/if}
    </div>
  {/snippet}
</Loadable>

<style>
  .address {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    overflow-wrap: anywhere;
  }
  .end {
    align-items: flex-end;
  }
  .records {
    display: grid;
    gap: var(--sp-3);
  }
  dl {
    padding: 4px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  dl div {
    display: grid;
    grid-template-columns: 64px minmax(0, 1fr);
    align-items: center;
    min-height: 34px;
  }
  dt {
    color: var(--text-2);
  }
  dd {
    display: flex;
    justify-content: space-between;
    align-items: center;
    overflow-wrap: anywhere;
  }
  .wrap-any {
    overflow-wrap: anywhere;
  }
</style>
