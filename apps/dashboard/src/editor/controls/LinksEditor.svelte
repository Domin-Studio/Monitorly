<script lang="ts">
  import { Button, Field, Input } from "../../ui";
  import { completeLink, linkProblem } from "../model/links";
  import type { Link } from "../model/types";
  import ListEditor from "./ListEditor.svelte";

  interface Props {
    label: string;
    links: Link[];
    onchange: (links: Link[]) => void;
  }
  let { label, links, onchange }: Props = $props();
</script>

<Field {label} group>
  <div class="links">
    <ListEditor items={links} name={(l, i) => l.label || `link ${i + 1}`} {onchange} empty="No links yet.">
      {#snippet item(link, i, patch)}
        <div class="link">
          <Input
            aria-label="Text of link {i + 1}"
            placeholder="Text"
            id={undefined}
            bind:value={() => link.label, (v) => patch({ label: String(v) })}
          />
          <Input
            type="url"
            aria-label="Address of link {i + 1}"
            placeholder="https://"
            id={undefined}
            aria-invalid={linkProblem(link.url) !== null || undefined}
            bind:value={() => link.url, (v) => patch({ url: String(v) })}
            onblur={() => completeLink(link.url) !== link.url && patch({ url: completeLink(link.url) })}
          />
          {#if linkProblem(link.url)}<p class="problem">{linkProblem(link.url)}</p>{/if}
        </div>
      {/snippet}
    </ListEditor>
    <Button size="sm" icon="plus" onclick={() => onchange([...links, { label: "", url: "" }])}>
      Add link
    </Button>
  </div>
</Field>

<style>
  .links {
    display: grid;
    gap: var(--sp-2);
    justify-items: start;
  }
  .links > :global(ul),
  .links > :global(p) {
    width: 100%;
  }
  .link {
    display: grid;
    gap: 4px;
  }
  .problem {
    font-size: var(--fs-xs);
    color: var(--down);
  }
</style>
