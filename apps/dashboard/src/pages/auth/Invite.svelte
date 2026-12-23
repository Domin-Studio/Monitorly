<script lang="ts">
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api } from "../../lib/api";
  import { Form } from "../../lib/form.svelte";
  import { go, route } from "../../lib/location.svelte";
  import { session } from "../../lib/session.svelte";
  import type { Organisation } from "../../lib/types";
  import { Button, Callout, toast } from "../../ui";

  const token = route.query.get("token") ?? "";
  const form = new Form({ inline: true });

  async function accept() {
    await form.submit(async () => {
      const org = await api.post<Organisation>("/me/invitations/accept", { token });
      session.select(org.id);
      await session.load();
      toast.success(`You are now a member of ${org.name}.`);
      await go("/", { replace: true });
    });
  }
</script>

{#if !token}
  <AuthLayout
    title="Link incomplete"
    text="The address has no invitation token. Open the link from the email again."
  >
    <Button href="/" full>Go to the dashboard</Button>
  </AuthLayout>
{:else if session.user}
  <AuthLayout
    title="Accept the invitation"
    text="You are signed in as {session.user.email}. The organisation is added to this account."
  >
    <div class="stack">
      {#if form.message}<Callout tone="danger">{form.message}</Callout>{/if}
      <Button variant="primary" loading={form.busy} onclick={accept} full>Accept invitation</Button>
      <Button variant="ghost" onclick={() => session.logout()} full>Use another account</Button>
    </div>
  </AuthLayout>
{:else}
  <AuthLayout title="You have been invited" text="Create an account or sign in to join the organisation.">
    <div class="stack">
      <Button variant="primary" href="/register?invite={encodeURIComponent(token)}" full>
        Create account
      </Button>
      <Button href="/login?next={encodeURIComponent(`/invite?token=${token}`)}" full>Sign in</Button>
    </div>
  </AuthLayout>
{/if}
