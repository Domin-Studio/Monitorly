import type { ChannelField, ChannelKind, JsonObject } from "./types";

export function channelDefaults(kind: ChannelKind): JsonObject {
  return Object.fromEntries(
    kind.fields.map((f) => [
      f.name,
      structuredClone(f.default ?? (f.type === "bool" ? false : f.type === "list" ? [] : "")),
    ]),
  );
}
/** The label already says "optional", so the server's hint does not repeat it. */
export const fieldHelp = (field: ChannelField) => field.help.replace(/^Optional\.\s*/, "") || undefined;

export function channelProblems(kind: ChannelKind, config: JsonObject): Record<string, string> {
  const out: Record<string, string> = {};
  for (const f of kind.fields) {
    const v = config[f.name];
    const empty =
      v === undefined ||
      v === null ||
      (typeof v === "string" && !v.trim()) ||
      (Array.isArray(v) && !v.length);
    if (f.required && empty) out[f.name] = "This is required.";
  }
  return out;
}

/** Empty optional numbers must be left out rather than sent as text. */
export function channelConfig(kind: ChannelKind, config: JsonObject): JsonObject {
  return Object.fromEntries(
    kind.fields.flatMap((f) => {
      const v = config[f.name];
      if (f.type === "number") return v === "" || v === null || v === undefined ? [] : [[f.name, Number(v)]];
      return v === undefined || v === null ? [] : [[f.name, v]];
    }),
  );
}
