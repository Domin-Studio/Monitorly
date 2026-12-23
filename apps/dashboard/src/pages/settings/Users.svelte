<script lang="ts">
  import PagedTable from "../../components/PagedTable.svelte";
  import Section from "../../components/Section.svelte";
  import TimeAgo from "../../components/TimeAgo.svelte";
  import { api } from "../../lib/api";
  import { PagedList } from "../../lib/list.svelte";
  import { session } from "../../lib/session.svelte";
  import type { User } from "../../lib/types";
  import { Badge, confirm, Menu, StatusDot, toast } from "../../ui";

  const list = new PagedList<User>(() => ({ path: "/admin/users" }));
  async function patch(u: User, change: Partial<User>, question?: Parameters<typeof confirm>[0]) {
    if (question && !(await confirm(question))) return;
    try {
      await api.patch(`/admin/users/${u.id}`, change);
      toast.success("User updated.");
    } catch (error) {
      toast.error(error);
    }
    void list.refetch();
  }
</script>

<Section
  title="Users"
  description="Everyone with an account on this server. Which organisations they belong to is managed under Members."
>
  <PagedTable {list} caption="Users" what="the users" emptyTitle="No users" dense={false}>
    {#snippet head()}<tr>
        <th>Name</th><th>State</th><th class="md">Two-factor</th><th class="md">Last sign-in</th><th></th>
      </tr>{/snippet}
    {#snippet row(u)}
      <tr>
        <td>
          <span class="name">{u.name}</span>{#if u.instance_admin}&nbsp;<Badge tone="accent">
              Administrator
            </Badge>{/if}
          <div class="small muted">{u.email}</div>
        </td>
        <td>
          {#if u.disabled}<StatusDot status="paused" label="Disabled" />{:else if !u.email_verified}<StatusDot
              status="pending"
              label="Email not confirmed"
            />{:else}<StatusDot status="up" label="Active" />{/if}
        </td>
        <td class="md">{u.totp_enabled ? "On" : "Off"}</td>
        <td class="md"><TimeAgo at={u.last_login_at} /></td>
        <td class="actions">
          {#if u.id !== session.user?.id}
            <Menu
              label="Actions for {u.name}"
              items={[
                u.instance_admin
                  ? {
                      label: "Remove administrator rights",
                      icon: "shield",
                      onselect: () => void patch(u, { instance_admin: false }),
                    }
                  : {
                      label: "Make administrator",
                      icon: "shield",
                      onselect: () =>
                        void patch(
                          u,
                          { instance_admin: true },
                          {
                            title: `Make ${u.name} an administrator?`,
                            message: "Administrators manage users, plugins and all settings of this server.",
                            confirmLabel: "Make administrator",
                          },
                        ),
                    },
                u.disabled
                  ? {
                      label: "Enable account",
                      icon: "play",
                      onselect: () => void patch(u, { disabled: false }),
                    }
                  : {
                      label: "Disable account",
                      icon: "pause",
                      danger: true,
                      onselect: () =>
                        void patch(
                          u,
                          { disabled: true },
                          {
                            title: `Disable ${u.name}?`,
                            message: "Their sessions end and they can no longer sign in. Nothing is deleted.",
                            confirmLabel: "Disable account",
                            danger: true,
                          },
                        ),
                    },
              ]}
            />
          {/if}
        </td>
      </tr>
    {/snippet}
  </PagedTable>
</Section>

<style>
  .name {
    font-weight: 550;
  }
</style>
