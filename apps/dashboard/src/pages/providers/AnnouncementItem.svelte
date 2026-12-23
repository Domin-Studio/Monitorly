<script lang="ts">
  import { dateTime, duration } from "../../lib/format";
  import { impactNames, stateNames } from "../../lib/providers";
  import type { ProviderIncident } from "../../lib/types";
  import { Icon, StatusDot } from "../../ui";

  interface Props {
    item: ProviderIncident;
    provider?: string;
  }
  let { item, provider }: Props = $props();
  const status = $derived(
    item.kind === "maintenance"
      ? "maintenance"
      : item.state === "resolved"
        ? "up"
        : item.impact === "critical" || item.impact === "major"
          ? "down"
          : "degraded",
  );
  const places = $derived([...item.components, ...item.regions]);
</script>

<article>
  <span class="mark"><StatusDot {status} size={12} /></span>
  <div>
    <h3>{item.title}</h3>
    <p class="meta">
      {#if provider}<span class="provider">{provider}</span>{/if}
      <span>
        {item.kind === "maintenance" ? "Maintenance" : "Incident"}, {stateNames[item.state].toLowerCase()}
      </span>
      {#if item.kind === "incident" && item.impact !== "none"}<span>{impactNames[item.impact]}</span>{/if}
      <span>
        {dateTime(item.starts_at)}{item.ends_at ? `, ${duration(item.ends_at - item.starts_at)}` : ""}
      </span>
    </p>
    {#if places.length}<p class="small muted">
        {places.slice(0, 8).join(", ")}{places.length > 8 ? ` and ${places.length - 8} more` : ""}
      </p>{/if}
    {#if item.body}
      {#if item.body.length > 280}
        <details>
          <summary>{item.body.slice(0, 220).trimEnd()}…</summary>
          <p class="body">{item.body}</p>
        </details>
      {:else}<p class="body">{item.body}</p>{/if}
    {/if}
    {#if item.url}<a class="small" href={item.url} target="_blank" rel="noopener noreferrer">
        Read at the provider <Icon name="external" />
      </a>{/if}
  </div>
</article>

<style>
  article {
    display: grid;
    grid-template-columns: 20px minmax(0, 1fr);
    padding: var(--sp-4) 0;
    border-bottom: 1px solid var(--border);
    overflow-wrap: anywhere;
  }
  .mark {
    padding-top: 4px;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0 12px;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .provider {
    color: var(--text);
    font-weight: 550;
  }
  .body {
    max-width: 76ch;
    margin-top: 6px;
    white-space: pre-line;
  }
  summary {
    max-width: 76ch;
    margin-top: 6px;
    cursor: pointer;
    list-style: none;
  }
  details[open] summary {
    height: 0;
    overflow: hidden;
    margin: 0;
  }
  a {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 6px;
  }
</style>
