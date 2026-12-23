<script lang="ts">
  import Button from "./Button.svelte";
  import { pendingConfirm } from "./confirm.svelte";
  import Dialog from "./Dialog.svelte";
  import Field from "./Field.svelte";
  import Input from "./Input.svelte";

  const current = $derived(pendingConfirm.current);
  let typed = $state("");
  const ready = $derived(!current?.typeToConfirm || typed.trim() === current.typeToConfirm);

  function finish(ok: boolean) {
    const pending = pendingConfirm.current;
    pendingConfirm.current = undefined;
    typed = "";
    pending?.resolve(ok);
  }
</script>

{#if current}
  <Dialog
    open
    title={current.title}
    size="sm"
    onclose={() => finish(false)}
    onsubmit={() => ready && finish(true)}
  >
    <div class="stack">
      <p class="muted">{current.message}</p>
      {#if current.typeToConfirm}
        <Field label="Type {current.typeToConfirm} to continue">
          <Input bind:value={typed} autocomplete="off" />
        </Field>
      {/if}
    </div>
    {#snippet footer()}
      <Button onclick={() => finish(false)}>Cancel</Button>
      <Button type="submit" variant={current.danger ? "danger" : "primary"} disabled={!ready}>
        {current.confirmLabel}
      </Button>
    {/snippet}
  </Dialog>
{/if}
