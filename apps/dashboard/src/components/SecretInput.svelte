<script lang="ts" module>
  import { all } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import type { Secret } from "../lib/types";

  const cache = $state<{ org?: string; secrets: Secret[] }>({ secrets: [] });
  async function loadSecrets() {
    if (!session.can("secrets:read") || cache.org === session.orgId) return;
    cache.secrets = (await all<Secret>(`${session.base}/secrets`)).filter((s) => !s.monitor_id);
    cache.org = session.orgId ?? undefined;
  }
</script>

<script lang="ts">
  import { tick } from "svelte";
  import { Button, Icon, toast } from "../ui";
  import Input from "../ui/Input.svelte";
  import Menu from "../ui/Menu.svelte";
  import IconButton from "../ui/IconButton.svelte";
  import Textarea from "../ui/Textarea.svelte";
  import { MASK } from "../lib/types";

  interface Props {
    value?: string | null;
    /** Hides the text while typing. References stay readable. */
    sensitive?: boolean;
    multiline?: boolean;
    rows?: number;
    mono?: boolean;
    placeholder?: string;
    label?: string;
    disabled?: boolean;
    type?: "text" | "url";
  }
  let {
    value = $bindable(""),
    sensitive = false,
    multiline = false,
    rows = 4,
    mono = true,
    placeholder,
    label,
    disabled = false,
    type = "text",
  }: Props = $props();
  const uid = $props.id();
  let element = $state<HTMLInputElement | HTMLTextAreaElement>();
  // Written by the server when it moved a credential of this monitor into the vault, or a masked setting.
  const isStored = (text: string | null | undefined) =>
    text === MASK || /^\{\{secret:monitor\.[^{}]+\}\}$/.test(text ?? "");
  let previous = $state<string>();
  const stored = $derived(isStored(value));
  const hidden = $derived(sensitive && !(value ?? "").includes("{{"));

  function insert(name: string) {
    const text = `{{secret:${name}}}`;
    const current = value ?? "";
    // A credential is replaced as a whole; other text keeps what is around the cursor.
    if (sensitive) value = text;
    else {
      const start = element?.selectionStart ?? current.length;
      const end = element?.selectionEnd ?? start;
      value = current.slice(0, start) + text + current.slice(end);
    }
    element?.focus();
  }
  const items = $derived(
    cache.secrets.length
      ? cache.secrets.map((s) => ({
          label: s.name,
          hint: s.source === "env" ? "environment" : "",
          onselect: () => insert(s.name),
        }))
      : [
          session.can("secrets:read")
            ? { label: "Create a secret in the vault", icon: "plus" as const, href: "/settings/secrets" }
            : { label: "Type {{secret:NAME}} to use one", disabled: true },
        ],
  );
</script>

{#if stored}
  <div class="stored">
    <span><Icon name="lock" />Stored securely</span>
    <Button
      size="sm"
      {disabled}
      onclick={async () => {
        previous = value ?? undefined;
        value = "";
        await tick();
        element?.focus();
      }}
    >
      Replace
    </Button>
  </div>
{:else}
  <div class={["secret", multiline && "multi"]}>
    {#if multiline}
      <Textarea
        bind:value
        bind:element={element as HTMLTextAreaElement}
        {rows}
        {mono}
        {placeholder}
        {disabled}
        aria-label={label}
      />
    {:else}
      <Input
        bind:value={() => value ?? "", (next) => (value = String(next ?? ""))}
        bind:element={element as HTMLInputElement}
        type={hidden ? "password" : type}
        {mono}
        {placeholder}
        {disabled}
        aria-label={label}
        autocomplete={sensitive ? "new-password" : "off"}
      />
    {/if}
    <span
      id={uid}
      class="pick"
      onpointerenter={() => loadSecrets().catch(toast.error)}
      onfocusin={() => loadSecrets().catch(toast.error)}
      role="presentation"
    >
      <Menu label="Insert a secret" {items}>
        {#snippet trigger(props)}
          <IconButton icon="key" label="Insert a secret" variant="secondary" {disabled} {...props} />
        {/snippet}
      </Menu>
    </span>
  </div>
  {#if previous && !value}
    <button type="button" class="keep" onclick={() => ((value = previous ?? ""), (previous = undefined))}>
      Keep the stored value
    </button>
  {/if}
{/if}

<style>
  .stored {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    min-height: var(--control-h);
    padding-left: 10px;
    padding-right: 3px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--text-2);
  }
  .stored span {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .keep {
    justify-self: start;
    align-self: flex-start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent-text);
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .secret {
    display: flex;
    align-items: flex-start;
    gap: 6px;
  }
  .secret > :global(:first-child) {
    flex: 1;
    min-width: 0;
  }
</style>
