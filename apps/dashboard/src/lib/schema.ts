import type { Json, JsonSchema } from "./types";

export const isSensitive = (schema: JsonSchema) => schema.format === "password" || schema.sensitive === true;

export function schemaDefault(schema: JsonSchema): Json {
  return structuredClone(schema.default ?? null);
}

/** True when the schema describes at least one field. */
export const hasFields = (schema: JsonSchema | null | undefined) =>
  Object.keys(schema?.properties ?? {}).length > 0;
