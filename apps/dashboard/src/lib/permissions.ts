import type { Role } from "./types";

export const ROLES: readonly Role[] = ["viewer", "editor", "admin", "owner"];

const ADMIN_SCOPES = new Set([
  "agents:write",
  "secrets:read",
  "secrets:write",
  "members:read",
  "members:write",
  "audit:read",
  "org:write",
]);

/** Same order as `Scope::ALL` in crates/core/src/permission.rs. */
export const SCOPES = [
  "monitors:read",
  "monitors:write",
  "incidents:read",
  "incidents:write",
  "status_pages:read",
  "status_pages:write",
  "agents:read",
  "agents:write",
  "providers:read",
  "providers:write",
  "notifications:read",
  "notifications:write",
  "automations:read",
  "automations:write",
  "analytics:read",
  "plugins:read",
  "secrets:read",
  "secrets:write",
  "members:read",
  "members:write",
  "audit:read",
  "org:write",
] as const;
export type Scope = (typeof SCOPES)[number];

export function neededRole(scope: Scope): Role {
  if (ADMIN_SCOPES.has(scope)) return "admin";
  return scope.endsWith(":write") ? "editor" : "viewer";
}

export function roleAllows(role: Role | null | undefined, scope: Scope): boolean {
  return Boolean(role) && ROLES.indexOf(role as Role) >= ROLES.indexOf(neededRole(scope));
}

/** Roles a member may hand out: nobody can grant more than they have. */
export function assignableRoles(role: Role | null | undefined): Role[] {
  return role ? ROLES.slice(0, ROLES.indexOf(role) + 1) : [];
}

export const roleNames: Record<Role, string> = {
  viewer: "Viewer",
  editor: "Editor",
  admin: "Admin",
  owner: "Owner",
};
export const roleDescriptions: Record<Role, string> = {
  viewer: "Reads everything except members, secrets and the audit log.",
  editor: "Manages monitors, incidents, status pages, notifications and automations.",
  admin: "Also manages agents, secrets, members and organisation settings.",
  owner: "Full control, including deleting the organisation.",
};

const areas: Record<string, string> = {
  monitors: "monitors",
  incidents: "incidents and maintenance",
  status_pages: "status pages",
  agents: "agents",
  providers: "providers",
  notifications: "notifications",
  automations: "automations",
  analytics: "analytics",
  plugins: "plugins",
  secrets: "secrets",
  members: "members",
  audit: "the audit log",
  org: "organisation settings",
};
/** `monitors:write` becomes "Change monitors". */
export function scopeLabel(scope: string): string {
  const [area, access] = scope.split(":");
  return `${access === "write" ? "Change" : "Read"} ${areas[area] ?? area}`;
}
