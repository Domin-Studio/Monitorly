<script lang="ts">
  import SecretInput from "../../components/SecretInput.svelte";
  import type { Header } from "../../lib/types";
  import { Button, IconButton, Input } from "../../ui";

  interface Props {
    headers: Header[];
    disabled?: boolean;
  }
  let { headers = $bindable(), disabled = false }: Props = $props();
  const known = ["authorization", "cookie", "x-api-key", "proxy-authorization"];
  const common = ["Accept", "Authorization", "Content-Type", "Cookie", "User-Agent", "X-API-Key"];
  const uid = $props.id();
</script>

<div class="stack tight">
  {#each headers as header, i (i)}
    <div class="line">
      <Input
        bind:value={header.name}
        placeholder="Name"
        aria-label="Header name"
        list="{uid}-names"
        mono
        {disabled}
      />
      <SecretInput
        bind:value={header.value}
        placeholder="Value"
        label="Value of {header.name || 'the header'}"
        sensitive={header.sensitive || known.includes(header.name.toLowerCase())}
        {disabled}
      />
      <IconButton
        icon="lock"
        label="Store the value in the vault"
        pressed={header.sensitive || known.includes(header.name.toLowerCase())}
        disabled={disabled || known.includes(header.name.toLowerCase())}
        onclick={() => (header.sensitive = !header.sensitive)}
      />
      <IconButton
        icon="trash"
        label="Remove header"
        {disabled}
        onclick={() => (headers = headers.filter((_, k) => k !== i))}
      />
    </div>
  {/each}
  <datalist id="{uid}-names">
    {#each common as name (name)}<option value={name}></option>{/each}
  </datalist>
  <div>
    <Button
      size="sm"
      icon="plus"
      {disabled}
      onclick={() => (headers = [...headers, { name: "", value: "", sensitive: false }])}
    >
      Add header
    </Button>
  </div>
</div>

<style>
  .line {
    display: grid;
    grid-template-columns: minmax(110px, 2fr) minmax(0, 3fr) auto auto;
    gap: 6px;
  }
  @media (max-width: 560px) {
    .line {
      grid-template-columns: minmax(0, 1fr) auto auto;
    }
    .line > :global(:nth-child(2)) {
      grid-row: 2;
      grid-column: 1 / -1;
    }
  }
</style>
