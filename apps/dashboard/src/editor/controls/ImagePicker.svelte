<script lang="ts">
  import { api } from "../../lib/api";
  import type { Asset } from "../../lib/types";
  import { Button, Callout, Dialog, EmptyState, Field, Icon, IconButton, Skeleton, confirm } from "../../ui";
  import { useEditor } from "../store.svelte";

  interface Props {
    label: string;
    help?: string;
    value: string;
    onchange: (url: string, asset?: Asset) => void;
  }
  let { label, help, value, onchange }: Props = $props();
  const store = useEditor();

  const TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml"];
  const MAX = 2 * 1024 * 1024;

  let open = $state(false);
  let error = $state("");
  let busy = $state(0);
  let over = $state(false);
  let input = $state<HTMLInputElement>();
  const asset = $derived(store.assets?.find((a) => a.url === value));

  async function show() {
    open = true;
    error = "";
    try {
      await store.loadAssets();
    } catch (e) {
      error = (e as Error).message;
    }
  }

  async function upload(files: Iterable<File> | null | undefined) {
    error = "";
    for (const file of files ?? []) {
      if (!TYPES.includes(file.type)) {
        error = `“${file.name}” is not a PNG, JPEG, WebP, GIF or SVG image.`;
        continue;
      }
      if (file.size > MAX) {
        error = `“${file.name}” is larger than 2 MB. Reduce its size and try again.`;
        continue;
      }
      busy++;
      try {
        const form = new FormData();
        form.append("file", file);
        const added = await api.post<Asset>(`${store.base}/assets`, form);
        store.assets = [added, ...(store.assets ?? [])];
        onchange(added.url, added);
        open = false;
      } catch (e) {
        error = (e as Error).message;
      } finally {
        busy--;
      }
    }
    if (input) input.value = "";
  }

  async function remove(target: Asset) {
    const ok = await confirm({
      title: "Delete image",
      message: `“${target.name}” disappears from every page that uses it, including published ones.`,
      confirmLabel: "Delete image",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.delete(`${store.base}/assets/${target.id}`);
      store.assets = store.assets?.filter((a) => a.id !== target.id) ?? null;
      if (value === target.url) onchange("");
    } catch (e) {
      error = (e as Error).message;
    }
  }
</script>

<Field {label} {help} group>
  <div class="current">
    <button
      type="button"
      class="thumb"
      onclick={show}
      aria-label="{value ? 'Replace' : 'Choose'} {label.toLowerCase()}"
    >
      {#if value}<img src={value} alt="" />{:else}<Icon name="image" size={20} />{/if}
    </button>
    <div class="grow">
      {#if asset}<p class="truncate small">{asset.name}</p>{/if}
      <div class="row">
        <Button size="sm" onclick={show}>{value ? "Replace" : "Choose image"}</Button>
        {#if value}<Button size="sm" variant="ghost" onclick={() => onchange("")}>Remove</Button>{/if}
      </div>
    </div>
  </div>
</Field>

<Dialog bind:open title="Choose an image" size="lg">
  <div class="stack">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class={["dropzone", over && "over"]}
      ondragover={(event) => {
        event.preventDefault();
        over = true;
      }}
      ondragleave={() => (over = false)}
      ondrop={(event) => {
        event.preventDefault();
        over = false;
        void upload(event.dataTransfer?.files);
      }}
    >
      <Button icon="upload" loading={busy > 0} onclick={() => input?.click()}>Upload image</Button>
      <p>or drop a file here. PNG, JPEG, WebP, GIF or SVG, up to 2 MB.</p>
      <input
        bind:this={input}
        type="file"
        accept={TYPES.join()}
        class="sr-only"
        tabindex="-1"
        aria-label="Image file"
        onchange={(event) => upload(event.currentTarget.files)}
      />
    </div>
    {#if error}<Callout tone="danger">{error}</Callout>{/if}
    {#if store.assets === null}
      {#if !error}<Skeleton rows={2} height={96} />{/if}
    {:else if store.assets.length === 0}
      <EmptyState
        compact
        title="No images yet"
        text="Uploaded images can be used on every page of this organisation."
      />
    {:else}
      <ul>
        {#each store.assets as image (image.id)}
          <li>
            <button
              type="button"
              class="choice"
              aria-pressed={image.url === value}
              onclick={() => {
                onchange(image.url, image);
                open = false;
              }}
            >
              <img src={image.url} alt="" loading="lazy" />
              <span class="truncate">{image.name}</span>
            </button>
            <span class="delete">
              <IconButton
                size="sm"
                variant="secondary"
                danger
                icon="trash"
                label="Delete {image.name}"
                onclick={() => remove(image)}
              />
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</Dialog>

<style>
  .current {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
  .thumb,
  .choice img {
    background: repeating-conic-gradient(var(--surface-2) 0 25%, var(--surface) 0 50%) 0 0 / 12px 12px;
  }
  .thumb {
    display: grid;
    place-items: center;
    flex: none;
    width: 56px;
    height: 56px;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    color: var(--text-3);
    overflow: hidden;
    cursor: pointer;
  }
  .thumb:hover {
    border-color: var(--text-3);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .dropzone {
    display: grid;
    justify-items: center;
    gap: var(--sp-2);
    padding: var(--sp-5);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    color: var(--text-2);
    font-size: var(--fs-sm);
    text-align: center;
  }
  .over {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(128px, 1fr));
    gap: var(--sp-3);
  }
  li {
    position: relative;
  }
  .choice {
    display: grid;
    gap: 4px;
    width: 100%;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
  }
  .choice img {
    aspect-ratio: 4 / 3;
    border-radius: var(--radius-sm);
  }
  .choice:hover {
    border-color: var(--text-3);
  }
  .choice[aria-pressed="true"] {
    outline: 2px solid var(--accent);
  }
  .delete {
    position: absolute;
    top: 8px;
    right: 8px;
    opacity: 0;
  }
  li:hover .delete,
  li:focus-within .delete {
    opacity: 1;
  }
  @media (pointer: coarse) {
    .delete {
      opacity: 1;
    }
  }
</style>
