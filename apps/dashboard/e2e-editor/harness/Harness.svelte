<script lang="ts">
  import StatusPageEditor from "../../src/editor/StatusPageEditor.svelte";
  import { ConfirmHost, Toaster } from "../../src/ui";

  let { pageId }: { pageId: string } = $props();
</script>

<StatusPageEditor {pageId} />
<Toaster />
<ConfirmHost />
