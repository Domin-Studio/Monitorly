<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import { isApiError } from "../lib/api";
  import { Button, EmptyState, Skeleton } from "../ui";

  interface Props {
    source: { data?: T; error?: Error; refetch: () => Promise<void> | void };
    children: Snippet<[T]>;
    /** Placeholder matching the final layout. */
    skeleton?: Snippet;
    rows?: number;
    /** Names what failed, e.g. "monitors". */
    what?: string;
  }
  let { source, children, skeleton, rows = 5, what = "this data" }: Props = $props();
</script>

{#if source.data !== undefined}
  {#if source.error}
    <p class="stale" role="status">
      Refreshing failed, so this may be out of date. {source.error.message}
      <button type="button" onclick={() => source.refetch()}>Try again</button>
    </p>
  {/if}
  {@render children(source.data)}
{:else if source.error}
  {#if isApiError(source.error) && source.error.status === 404}
    <EmptyState title="Not found" text="It may have been deleted, or it belongs to another organisation." />
  {:else if isApiError(source.error) && source.error.status === 403}
    <EmptyState
      title="No access"
      text="Your role does not include {what}. An organisation admin can change that."
    />
  {:else}
    <div role="alert">
      <EmptyState title="Could not load {what}" text={source.error.message}>
        <Button icon="refresh" onclick={() => source.refetch()}>Try again</Button>
      </EmptyState>
    </div>
  {/if}
{:else if skeleton}
  {@render skeleton()}
{:else}
  <Skeleton {rows} height={20} gap={22} />
{/if}

<style>
  .stale {
    margin-bottom: var(--sp-3);
    padding: 6px 10px;
    border-radius: var(--radius);
    background: var(--degraded-soft);
    font-size: var(--fs-sm);
  }
  button {
    padding: 0;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }
</style>
