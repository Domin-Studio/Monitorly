<script lang="ts">
  import { onMount } from "svelte";
  import StatusPageEditor from "../../editor/StatusPageEditor.svelte";
  import { go } from "../../lib/location.svelte";
  import { session } from "../../lib/session.svelte";

  interface Props {
    id: string;
  }
  let { id }: Props = $props();
  const allowed = session.can("status_pages:write");
  onMount(() => {
    if (!allowed) void go(`/status-pages/${id}`, { replace: true });
  });
</script>

{#if allowed}<StatusPageEditor pageId={id} />{/if}
