import type { JsonMapping, ProviderFormat, ProviderIncident } from "./types";

export const formatNames: Record<ProviderFormat, string> = {
  statuspage: "Statuspage",
  rss: "RSS",
  atom: "Atom",
  aws: "AWS Health",
  gcp: "Google Cloud",
  vultr: "Vultr",
  json: "JSON",
  webhook: "Incoming webhook",
  plugin: "Plugin",
};
export const stateNames: Record<ProviderIncident["state"], string> = {
  scheduled: "Scheduled",
  active: "Active",
  resolved: "Resolved",
};
export const impactNames: Record<ProviderIncident["impact"], string> = {
  none: "No impact",
  minor: "Minor impact",
  major: "Major impact",
  critical: "Critical impact",
};

type PathKey = Exclude<keyof JsonMapping, "state_values" | "kind_values" | "impact_values">;
export const mappingPaths: readonly { key: PathKey; label: string; example: string }[] = [
  { key: "items", label: "List of announcements", example: "data.incidents" },
  { key: "title", label: "Title", example: "name" },
  { key: "body", label: "Text", example: "updates.0.text" },
  { key: "state", label: "State", example: "status" },
  { key: "start", label: "Start", example: "started_at" },
  { key: "end", label: "End", example: "resolved_at" },
  { key: "updated", label: "Last update", example: "updated_at" },
  { key: "id", label: "Identifier", example: "id" },
  { key: "kind", label: "Incident or maintenance", example: "type" },
  { key: "impact", label: "Impact", example: "severity" },
  { key: "components", label: "Components", example: "components.name" },
  { key: "regions", label: "Regions", example: "regions" },
  { key: "url", label: "Link", example: "url" },
];

export const emptyMapping = (): JsonMapping => ({
  items: "",
  id: "",
  title: "",
  body: "",
  state: "",
  kind: "",
  impact: "",
  start: "",
  end: "",
  updated: "",
  components: "",
  regions: "",
  url: "",
  state_values: {},
  kind_values: {},
  impact_values: {},
});
