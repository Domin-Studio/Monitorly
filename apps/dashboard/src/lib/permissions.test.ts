import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { assignableRoles, neededRole, roleAllows, SCOPES, scopeLabel } from "./permissions";

it("follows the roles of the server", () => {
  expect(roleAllows("viewer", "monitors:read")).toBe(true);
  expect(roleAllows("viewer", "monitors:write")).toBe(false);
  expect(roleAllows("editor", "monitors:write")).toBe(true);
  expect(roleAllows("editor", "secrets:read")).toBe(false);
  expect(roleAllows("admin", "org:write")).toBe(true);
  expect(roleAllows(null, "monitors:read")).toBe(false);
  expect(SCOPES.filter((s) => neededRole(s) === "viewer").every((s) => s.endsWith(":read"))).toBe(true);
});

it("knows every scope of the core crate", () => {
  const source = readFileSync("../../crates/core/src/permission.rs", "utf8");
  const scopes = new Set(source.match(/"[a-z_]+:(read|write)"/g)?.map((s) => s.slice(1, -1)));
  expect([...scopes].sort()).toEqual([...SCOPES].sort());
});

it("never lets anybody grant more than they have", () => {
  expect(assignableRoles("editor")).toEqual(["viewer", "editor"]);
  expect(assignableRoles(null)).toEqual([]);
});

it("names scopes in words", () => {
  expect(scopeLabel("status_pages:write")).toBe("Change status pages");
  expect(scopeLabel("audit:read")).toBe("Read the audit log");
});
