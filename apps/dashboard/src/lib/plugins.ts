import type { JsonObject, JsonSchema, Plugin } from "./types";

export const trustNames: Record<Plugin["trust"], string> = {
  verified: "Verified",
  signed: "Signed",
  unsigned: "Unsigned",
};
export const trustText: Record<Plugin["trust"], string> = {
  verified: "Signed with a key this instance trusts.",
  signed: "Unchanged since its author signed it, but the key is not on your list of trusted keys.",
  unsigned: "Nothing proves who made this plugin or that it was not changed.",
};

const capabilityNames: Record<string, string> = {
  monitor: "Monitor type",
  notifier: "Notification channel",
  provider: "Provider feed",
  widget: "Overview panel",
  status_component: "Status page block",
  data_source: "Data source",
  auth_provider: "Sign-in method",
  action: "Automation step",
};
export const capabilityName = (type: string) => capabilityNames[type] ?? type;
export interface Capability {
  type: string;
  id: string;
  name: string;
  config_schema?: JsonSchema;
}
export const capabilities = (manifest: JsonObject): Capability[] =>
  (Array.isArray(manifest.capabilities) ? manifest.capabilities : []).map((c: JsonObject) => ({
    type: String(c.type),
    id: String(c.id ?? ""),
    name: String(c.name ?? c.title ?? ""),
    config_schema: c.config_schema,
  }));

/** Compares `1.10.0` and `1.9.2`; a pre-release sorts before its release. */
export function newer(a: string, b: string): boolean {
  const parse = (v: string) => {
    const [core, pre] = v.split("+")[0].split(/-(.*)/s);
    return { core: core.split(".").map(Number), pre };
  };
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++)
    if ((x.core[i] || 0) !== (y.core[i] || 0)) return (x.core[i] || 0) > (y.core[i] || 0);
  if (!x.pre || !y.pre) return Boolean(y.pre) && !x.pre;
  return x.pre.localeCompare(y.pre, "en", { numeric: true }) > 0;
}
