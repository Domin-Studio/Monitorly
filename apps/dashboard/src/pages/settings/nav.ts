import type { Scope } from "../../lib/permissions";

export interface SettingsEntry {
  id: string;
  label: string;
  group: string;
  /** Needs this permission in the organisation. */
  scope?: Scope;
  /** Only for administrators of the instance. */
  admin?: boolean;
  /** Works without an organisation. */
  personal?: boolean;
  load: () => Promise<{ default: any }>;
}

export const settingsNav: readonly SettingsEntry[] = [
  { id: "profile", label: "Profile", group: "You", personal: true, load: () => import("./Profile.svelte") },
  {
    id: "security",
    label: "Security",
    group: "You",
    personal: true,
    load: () => import("./Security.svelte"),
  },
  { id: "tokens", label: "API tokens", group: "You", load: () => import("./Tokens.svelte") },
  {
    id: "organisation",
    label: "General",
    group: "Organisation",
    load: () => import("./OrganisationSettings.svelte"),
  },
  {
    id: "members",
    label: "Members",
    group: "Organisation",
    scope: "members:read",
    load: () => import("./Members.svelte"),
  },
  {
    id: "automations",
    label: "Automations",
    group: "Organisation",
    scope: "automations:read",
    load: () => import("../automations/AutomationList.svelte"),
  },
  {
    id: "secrets",
    label: "Secrets",
    group: "Organisation",
    scope: "secrets:read",
    load: () => import("./Secrets.svelte"),
  },
  { id: "themes", label: "Themes", group: "Organisation", load: () => import("./Themes.svelte") },
  {
    id: "retention",
    label: "Data retention",
    group: "Organisation",
    load: () => import("./Retention.svelte"),
  },
  {
    id: "audit",
    label: "Audit log",
    group: "Organisation",
    scope: "audit:read",
    load: () => import("./AuditLog.svelte"),
  },
  {
    id: "instance",
    label: "General",
    group: "Instance",
    admin: true,
    personal: true,
    load: () => import("./Instance.svelte"),
  },
  {
    id: "email",
    label: "Email",
    group: "Instance",
    admin: true,
    personal: true,
    load: () => import("./Email.svelte"),
  },
  {
    id: "users",
    label: "Users",
    group: "Instance",
    admin: true,
    personal: true,
    load: () => import("./Users.svelte"),
  },
  {
    id: "system",
    label: "System",
    group: "Instance",
    admin: true,
    personal: true,
    load: () => import("./System.svelte"),
  },
];
