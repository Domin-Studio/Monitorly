<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import type { PagedList } from "../lib/list.svelte";
  import { Button, EmptyState, Table } from "../ui";
  import Loadable from "./Loadable.svelte";

  interface Props {
    list: PagedList<T>;
    /** Rows after client-side filtering; defaults to everything that is loaded. */
    items?: T[];
    caption: string;
    what: string;
    emptyTitle: string;
    emptyText?: string;
    head: Snippet;
    row: Snippet<[T]>;
    dense?: boolean;
  }
  let { list, items, caption, what, emptyTitle, emptyText, head, row, dense = true }: Props = $props();
  const rows = $derived<T[]>(items ?? list.items);
</script>

<Loadable
  source={{ data: list.loaded ? rows : undefined, error: list.error, refetch: () => list.refetch() }}
  {what}
  rows={6}
>
  {#snippet children(all)}
    {#if all.length}
      <Table {caption} {dense} {head}>
        {#each all as item, i (i)}{@render row(item)}{/each}
      </Table>
    {:else}
      <EmptyState compact title={emptyTitle} text={emptyText} />
    {/if}
    {#if list.cursor}
      <div class="more">
        <Button size="sm" loading={list.loading} onclick={() => list.more()}>Load more</Button>
      </div>
    {/if}
  {/snippet}
</Loadable>

<style>
  .more {
    padding-top: var(--sp-3);
  }
</style>
