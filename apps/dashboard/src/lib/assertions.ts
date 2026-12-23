import type { Assertion, AssertionOp, AssertionSource } from "./types";

export const sourceNames: Record<AssertionSource, string> = {
  body: "Body",
  json: "JSON value",
  header: "Header",
  status: "Status code",
  latency_ms: "Response time (ms)",
};
export const opNames: Record<AssertionOp, string> = {
  equals: "is",
  not_equals: "is not",
  contains: "contains",
  not_contains: "does not contain",
  matches: "matches",
  exists: "exists",
  not_exists: "does not exist",
  greater_than: "is more than",
  less_than: "is less than",
};
export const opTakesValue = (op: AssertionOp) => op !== "exists" && op !== "not_exists";
export const describeAssertion = (a: Assertion) =>
  [sourceNames[a.source], a.path, opNames[a.op], opTakesValue(a.op) ? a.value : ""].filter(Boolean).join(" ");
