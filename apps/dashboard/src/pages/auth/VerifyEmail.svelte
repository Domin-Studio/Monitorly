<script lang="ts">
  import AuthLayout from "../../components/AuthLayout.svelte";
  import { api } from "../../lib/api";
  import { route } from "../../lib/location.svelte";
  import { Button, Skeleton } from "../../ui";

  const token = route.query.get("token") ?? "";
  const result = token
    ? api.post("/auth/verify-email", { token }, { allow401: true })
    : Promise.reject(new Error("The address has no token. Open the link from the email again."));
</script>

{#await result}
  <AuthLayout title="Confirming your email"><Skeleton rows={2} /></AuthLayout>
{:then}
  <AuthLayout title="Email confirmed" text="Your address is verified.">
    <Button variant="primary" href="/" full>Continue</Button>
  </AuthLayout>
{:catch error}
  <AuthLayout title="Could not confirm the email" text={error.message}>
    <Button href="/login" full>Go to sign in</Button>
  </AuthLayout>
{/await}
