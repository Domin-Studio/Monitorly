<script lang="ts">
  import { trustNames, trustText } from "../../lib/plugins";
  import type { Plugin } from "../../lib/types";
  import { Badge, tooltip } from "../../ui";

  interface Props {
    trust: Plugin["trust"];
  }
  let { trust }: Props = $props();
</script>

<span {@attach tooltip(trustText[trust])}>
  <Badge tone={trust === "verified" ? "up" : trust === "unsigned" ? "degraded" : "neutral"}>
    {trustNames[trust]}
  </Badge>
</span>
