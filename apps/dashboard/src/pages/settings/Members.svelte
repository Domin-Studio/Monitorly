<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import { all, api } from "../../lib/api";
  import { emailProblem, Form } from "../../lib/form.svelte";
  import { date } from "../../lib/format";
  import { assignableRoles, roleDescriptions, roleNames, ROLES } from "../../lib/permissions";
  import { Resource } from "../../lib/resource.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Invitation, Member, Role } from "../../lib/types";
  import { Badge, Button, CodeBlock, confirm, Dialog, Field, Input, Select, Table, toast } from "../../ui";

  const base = session.base;
  const canWrite = session.can("members:write");
  const source = new Resource(async () => {
    const [members, invitations] = await Promise.all([
      all<Member>(`${base}/members`),
      all<Invitation>(`${base}/invitations`),
    ]);
    return { members, invitations };
  });
  const roles = $derived(assignableRoles(session.role).map((r) => ({ value: r, label: roleNames[r] })));
  const mayEdit = (m: Member) => canWrite && ROLES.indexOf(m.role) <= ROLES.indexOf(session.role ?? "viewer");

  async function setRole(m: Member, role: Role) {
    try {
      await api.patch(`${base}/members/${m.user_id}`, { role });
      toast.success(`${m.name} is now ${roleNames[role].toLowerCase()}.`);
    } catch (error) {
      toast.error(error);
    }
    void source.refetch();
  }
  async function remove(m: Member) {
    const self = m.user_id === session.user?.id;
    const ok = await confirm({
      title: self ? "Leave this organisation?" : `Remove ${m.name}?`,
      message: self
        ? "You lose access at once. Someone else has to invite you again."
        : "They lose access at once, and their API tokens stop working.",
      confirmLabel: self ? "Leave organisation" : "Remove member",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.delete(`${base}/members/${m.user_id}`);
      if (self) location.assign("/");
    } catch (error) {
      toast.error(error);
    }
    void source.refetch();
  }
  async function revoke(i: Invitation) {
    await api.delete(`${base}/invitations/${i.id}`).catch(toast.error);
    void source.refetch();
  }

  let open = $state(false);
  let email = $state("");
  let role = $state<Role>("editor");
  let url = $state<string>();
  const form = new Form();
  const invite = () =>
    form.submit(
      async () => {
        url = (await api.post<{ url: string }>(`${base}/invitations`, { email: email.trim(), role })).url;
        void source.refetch();
      },
      { email: emailProblem(email) },
    );
</script>

<Section title="Members" description="People who can open {session.org?.name}.">
  {#snippet actions()}
    {#if canWrite}<Button
        variant="primary"
        icon="plus"
        onclick={() => ((email = ""), (url = undefined), (form.errors = {}), (open = true))}
      >
        Invite
      </Button>{/if}
  {/snippet}
  <Loadable {source} what="the members">
    {#snippet children({ members, invitations })}
      <div class="stack loose">
        <Table caption="Members">
          {#snippet head()}<tr><th>Name</th><th>Role</th><th class="md">Joined</th><th></th></tr>{/snippet}
          {#each members as m (m.user_id)}
            <tr>
              <td>
                <span class="name">{m.name}</span>{#if m.user_id === session.user?.id}&nbsp;<Badge>
                    You
                  </Badge>{/if}
                <div class="small muted email">
                  {m.email.split("@")[0]}<wbr />@{m.email.split("@")[1]}
                </div>
              </td>
              <td class="role">
                {#if mayEdit(m)}<Select
                    size="sm"
                    aria-label="Role of {m.name}"
                    value={m.role}
                    options={roles}
                    onchange={(r) => setRole(m, r)}
                  />{:else}{roleNames[m.role]}{/if}
              </td>
              <td class="md">{date(m.joined_at)}</td>
              <td class="actions">
                {#if mayEdit(m)}<Button size="sm" variant="ghost" onclick={() => remove(m)}>
                    {m.user_id === session.user?.id ? "Leave" : "Remove"}
                  </Button>{/if}
              </td>
            </tr>
          {/each}
        </Table>
        {#if invitations.length}
          <div class="stack tight">
            <h3>Open invitations</h3>
            <Table caption="Open invitations" dense>
              {#snippet head()}<tr>
                  <th>Email</th><th>Role</th><th class="md">Invited by</th><th class="md">Valid until</th><th
                  ></th>
                </tr>{/snippet}
              {#each invitations as i (i.id)}
                <tr>
                  <td>{i.email}</td><td>{roleNames[i.role]}</td><td class="md">{i.invited_by}</td><td
                    class="md"
                  >
                    {date(i.expires_at)}
                  </td><td class="actions">
                    {#if canWrite}<Button size="sm" variant="ghost" onclick={() => revoke(i)}>
                        Withdraw
                      </Button>{/if}
                  </td>
                </tr>
              {/each}
            </Table>
          </div>
        {/if}
        <dl>
          {#each ROLES as r (r)}<div>
              <dt>{roleNames[r]}</dt>
              <dd class="muted">{roleDescriptions[r]}</dd>
            </div>{/each}
        </dl>
      </div>
    {/snippet}
  </Loadable>
</Section>

<Dialog
  bind:open
  title={url ? "Invitation created" : "Invite someone"}
  size="sm"
  onsubmit={url ? () => (open = false) : invite}
>
  {#if url}
    <div class="stack">
      <p>
        If email is set up, {email} receives this link shortly. You can also pass it on yourself. It works once,
        for 7 days.
      </p>
      <CodeBlock code={url} wrap copyLabel="Copy link" />
    </div>
  {:else}
    <div class="stack">
      <Field label="Email" error={form.errors.email}>
        <Input type="email" bind:value={email} autofocus />
      </Field>
      <Field label="Role" help={roleDescriptions[role]} error={form.errors.role}>
        <Select bind:value={role} options={roles} />
      </Field>
    </div>
  {/if}
  {#snippet footer()}
    {#if url}<Button type="submit" variant="primary">Done</Button>
    {:else}<Button onclick={() => (open = false)}>Cancel</Button><Button
        type="submit"
        variant="primary"
        loading={form.busy}
      >
        Invite
      </Button>{/if}
  {/snippet}
</Dialog>

<style>
  .name {
    font-weight: 550;
  }
  .role {
    width: 150px;
    min-width: 112px;
  }
  .email {
    overflow-wrap: anywhere;
  }
  dl {
    display: grid;
    gap: 4px;
    font-size: var(--fs-sm);
  }
  dl div {
    display: grid;
    grid-template-columns: 70px minmax(0, 1fr);
  }
  @media (max-width: 560px) {
    .role {
      width: 112px;
    }
  }
</style>
