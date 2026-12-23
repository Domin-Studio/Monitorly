<script lang="ts">
  import Loadable from "../../components/Loadable.svelte";
  import Section from "../../components/Section.svelte";
  import { api } from "../../lib/api";
  import { bytes, duration, number } from "../../lib/format";
  import { Resource } from "../../lib/resource.svelte";
  import type { SystemInfo } from "../../lib/types";
  import { Callout, StatusDot } from "../../ui";

  const source = new Resource((signal) => api.get<SystemInfo>("/admin/system", undefined, { signal }), {
    every: 10_000,
  });
  const databases: Record<string, string> = {
    sqlite: "SQLite",
    postgres: "PostgreSQL",
    mysql: "MySQL",
    mariadb: "MariaDB",
  };
</script>

<Loadable {source} what="the system state">
  {#snippet children(s)}
    <div class="stack loose">
      {#if s.scheduler.lag_ms > 5000}
        <Callout tone="warning" title="Checks start late">
          The scheduler is {duration(s.scheduler.lag_ms)} behind. Raise the intervals of some monitors or give the
          server more processor time.
        </Callout>
      {/if}
      <Section title="Server">
        <dl>
          <div>
            <dt>Version</dt>
            <dd>{s.version}</dd>
          </div>
          <div>
            <dt>Running for</dt>
            <dd>{duration(s.uptime_secs * 1000)}</dd>
          </div>
          <div>
            <dt>Memory</dt>
            <dd>{bytes(s.memory_bytes)}</dd>
          </div>
          <div>
            <dt>Connected agents</dt>
            <dd>{number(s.agents_online)}</dd>
          </div>
        </dl>
      </Section>
      <Section title="Database">
        <dl>
          <div>
            <dt>State</dt>
            <dd>
              <StatusDot
                status={s.database.ok ? "up" : "down"}
                label={s.database.ok ? "Reachable" : "Not reachable"}
              />
            </dd>
          </div>
          <div>
            <dt>Type</dt>
            <dd>{databases[s.database.type] ?? s.database.type}</dd>
          </div>
          <div>
            <dt>Version</dt>
            <dd>{s.database.version}</dd>
          </div>
          <div>
            <dt>Size</dt>
            <dd>{bytes(s.database.size_bytes)}</dd>
          </div>
          <div>
            <dt>Waiting writes</dt>
            <dd>{number(s.writer_queue)}</dd>
          </div>
        </dl>
      </Section>
      <Section title="Work">
        <dl>
          <div>
            <dt>Active monitors</dt>
            <dd>{number(s.scheduler.monitors)}</dd>
          </div>
          <div>
            <dt>Checks running</dt>
            <dd>{number(s.scheduler.running)}</dd>
          </div>
          <div>
            <dt>Checks waiting</dt>
            <dd>{number(s.scheduler.queued)}</dd>
          </div>
          <div>
            <dt>Delay of checks</dt>
            <dd>{number(s.scheduler.lag_ms)} ms</dd>
          </div>
          <div>
            <dt>Messages waiting</dt>
            <dd>{number(s.deliveries_pending)}</dd>
          </div>
        </dl>
      </Section>
    </div>
  {/snippet}
</Loadable>

<style>
  dl div {
    display: grid;
    grid-template-columns: 180px minmax(0, 1fr);
    padding: 7px 0;
    border-bottom: 1px solid var(--border);
  }
  dt {
    color: var(--text-2);
  }
  dd {
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
</style>
