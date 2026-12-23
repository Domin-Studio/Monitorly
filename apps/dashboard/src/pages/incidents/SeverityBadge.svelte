<script lang="ts">
  import { severityNames } from "../../lib/incidents";
  import type { IncidentSeverity } from "../../lib/types";
  import { Badge } from "../../ui";

  interface Props {
    severity: IncidentSeverity;
  }
  let { severity }: Props = $props();
</script>

<Badge tone={severity === "critical" ? "down" : severity === "major" ? "degraded" : "neutral"}>
  {severityNames[severity]}
</Badge>
