import type { IncomingMessage, ServerResponse } from "node:http";
import type { Duplex } from "node:stream";
import { defaultTheme } from "../src/editor/model/schema.ts";
import { defaultSettings } from "../src/lib/monitors.ts";
import type * as T from "../src/lib/types.ts";
import {
  createState,
  DAY,
  dayBars,
  HOUR,
  hourBars,
  id,
  layout,
  MIN,
  permissionsOf,
  series,
  stats,
  type State,
} from "./data.ts";
import { accept, type MockSocket } from "./websocket.ts";

class HttpError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly fields?: Record<string, string>,
  ) {
    super(message);
  }
}
const invalid = (field: string, message: string) =>
  new HttpError(422, "validation_failed", "Some fields need attention.", { [field]: message });

interface Context {
  state: State;
  params: string[];
  query: URLSearchParams;
  body: any;
  push: (message: T.LiveMessage) => void;
  response: ServerResponse;
}
type Handler = (context: Context) => unknown;
class Raw {
  constructor(
    readonly body: string,
    readonly type: string,
    readonly name?: string,
  ) {}
}

const states = new Map<string, State>();
const sockets = new Map<string, Set<MockSocket>>();
const routes: { method: string; pattern: RegExp; handler: Handler }[] = [];
const on = (method: string, path: string, handler: Handler) =>
  routes.push({
    method,
    pattern: new RegExp(`^${path.replace("ORG", "/orgs/org_1").replaceAll("*", "([^/]+)")}$`),
    handler,
  });

const page = <V>(items: V[], query: URLSearchParams): T.Page<V> => {
  const start = Number(query.get("cursor") ?? 0);
  const limit = Math.min(200, Number(query.get("limit") ?? 50));
  return {
    data: items.slice(start, start + limit),
    next_cursor: start + limit < items.length ? String(start + limit) : null,
  };
};
const find = <V extends { id: string }>(items: V[], wanted: string): V => {
  const item = items.find((i) => i.id === wanted);
  if (!item) throw new HttpError(404, "not_found", "Not found.");
  return item;
};
const remove = <V extends { id: string }>(items: V[], wanted: string) =>
  void items.splice(items.indexOf(find(items, wanted)), 1);
const need = (state: State, ...roles: T.Role[]) => {
  if (!roles.includes(state.org.role as T.Role))
    throw new HttpError(403, "forbidden", "Your role does not allow this.");
};
const editor = (s: State) => need(s, "editor", "admin", "owner");
const admin = (s: State) => need(s, "admin", "owner");

/** List, create, update and delete for collections without special behaviour. */
function crud<V extends { id: string }>(
  path: string,
  list: (s: State) => V[],
  create: (body: any, s: State) => V,
  options: {
    guard?: (s: State) => void;
    collection?: string;
    wrap?: (v: V) => unknown;
    first?: boolean;
  } = {},
) {
  const guard = options.guard ?? editor;
  const changed = (c: Context, item: string) =>
    options.collection && c.push({ type: "changed", collection: options.collection, id: item });
  on("GET", path, ({ state, query }) => page(list(state), query));
  on("GET", `${path}/*`, ({ state, params }) => find(list(state), params[0]));
  on("POST", path, (c) => {
    guard(c.state);
    if ("name" in c.body && !c.body.name?.trim()) throw invalid("name", "is required");
    const item = create(c.body, c.state);
    if (options.first) list(c.state).unshift(item);
    else list(c.state).push(item);
    changed(c, item.id);
    return options.wrap ? options.wrap(item) : item;
  });
  on("PATCH", `${path}/*`, (c) => {
    guard(c.state);
    const item = Object.assign(find(list(c.state), c.params[0]), c.body);
    changed(c, item.id);
    return item;
  });
  on("DELETE", `${path}/*`, (c) => {
    guard(c.state);
    remove(list(c.state), c.params[0]);
    changed(c, c.params[0]);
  });
}

// Setup and session
on("GET", "/setup", ({ state }) => ({
  needed: state.needsSetup,
  database_configured: false,
  defaults: { public_url: "", database_url: "sqlite://data/monitorly.db" },
}));
on("POST", "/setup/test-database", ({ body }) =>
  /wrong/.test(body.database_url)
    ? { ok: false, message: 'password authentication failed for user "monitorly"' }
    : {
        ok: true,
        message: "Connected.",
        version: body.database_url.startsWith("postgres") ? "PostgreSQL 18.1" : "SQLite 3.51",
      },
);
on("POST", "/setup/test-email", ({ body }) => ({ ok: true, message: `Sent to ${body.to}.` }));
on("POST", "/setup", ({ state, body }) => {
  if (body.token !== "setup-token") throw invalid("token", "is not the token from the server log");
  state.needsSetup = false;
  state.user = { ...state.user, ...{ name: body.admin.name, email: body.admin.email } };
  state.password = body.admin.password;
  state.org.name = body.organisation;
  return { ok: true };
});
on("GET", "/auth/config", ({ state }) => ({
  registration: "open",
  email_enabled: true,
  auth_plugins: state.plugins.length ? [{ id: "monitorly.ldap", name: "Company directory" }] : [],
  version: "0.1.0",
}));
on("POST", "/auth/login", ({ state, body }) => {
  if (body.email !== state.user.email || body.password !== state.password)
    throw new HttpError(401, "invalid_credentials", "Email or password is wrong.");
  if (state.totpAsked && !body.code) throw new HttpError(401, "totp_required", "Enter your two-factor code.");
  if (state.totpAsked && body.code !== "123456")
    throw new HttpError(401, "invalid_credentials", "The code is not valid.");
  state.signedIn = true;
  return { user: state.user };
});
on("POST", "/auth/register", ({ state, body }) => ({
  user: { ...state.user, email: body.email, name: body.name },
  verification_required: true,
}));
on("POST", "/auth/logout", ({ state }) => void (state.signedIn = false));
for (const path of ["/auth/forgot", "/auth/reset", "/auth/verify-email", "/auth/resend-verification"])
  on("POST", path, () => undefined);
on("GET", "/me", ({ state }) => ({ user: state.user, organisations: [state.org] }));
on("PATCH", "/me", ({ state, body }) => Object.assign(state.user, body));
on("POST", "/me/password", ({ state, body }) => {
  if (body.current !== state.password) throw invalid("current", "is not correct");
  state.password = body.password;
});
on("POST", "/me/totp/start", ({ state, body }) => {
  if (body.password !== state.password) throw invalid("password", "is not correct");
  const cells = Array.from({ length: 441 }, (_, i) =>
    (i * 7919) % 13 < 6 ? `<path d="M${i % 21} ${Math.floor(i / 21)}h1v1h-1z"/>` : "",
  ).join("");
  return {
    secret: "JBSWY3DPEHPK3PXP",
    otpauth_url: "otpauth://totp/Monitorly:mara?secret=JBSWY3DPEHPK3PXP",
    qr_svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-2 -2 25 25"><path fill="#fff" d="M-2-2h25v25h-25z"/>${cells}</svg>`,
  };
});
on("POST", "/me/totp/confirm", ({ state, body }) => {
  if (body.code !== "123456") throw invalid("code", "is not valid");
  state.user.totp_enabled = true;
  return { recovery_codes: Array.from({ length: 8 }, (_, i) => `${1000 + i * 137}-${7000 - i * 211}`) };
});
on("POST", "/me/totp/disable", ({ state }) => void (state.user.totp_enabled = false));
on("GET", "/me/sessions", ({ state, query }) => page(state.sessions, query));
on("DELETE", "/me/sessions", ({ state }) => void (state.sessions = state.sessions.filter((s) => s.current)));
on("DELETE", "/me/sessions/*", ({ state, params }) => remove(state.sessions, params[0]));
on("POST", "/me/invitations/accept", ({ state }) => state.org);

// Organisation
on("GET", "ORG", ({ state }) => state.org);
on("PATCH", "ORG", ({ state, body }) => {
  admin(state);
  state.org = { ...state.org, ...body, settings: { ...state.org.settings, ...body.settings } };
  return state.org;
});
on("DELETE", "ORG", () => undefined);
on("GET", "ORG/members", ({ state, query }) => (admin(state), page(state.members, query)));
on("PATCH", "ORG/members/*", ({ state, params, body }) =>
  Object.assign(state.members.find((m) => m.user_id === params[0]) as T.Member, body),
);
on(
  "DELETE",
  "ORG/members/*",
  ({ state, params }) => void (state.members = state.members.filter((m) => m.user_id !== params[0])),
);
on("GET", "ORG/invitations", ({ state, query }) => (admin(state), page(state.invitations, query)));
on("POST", "ORG/invitations", ({ state, body }) => {
  const invitation: T.Invitation = {
    id: id("inv"),
    ...body,
    invited_by: state.user.name,
    created_at: Date.now(),
    expires_at: Date.now() + 7 * DAY,
  };
  state.invitations.push(invitation);
  return { invitation, url: "https://monitor.northbeam.example/invite?token=inv_4c1e88d2" };
});
on("DELETE", "ORG/invitations/*", ({ state, params }) => remove(state.invitations, params[0]));
on("GET", "ORG/api-tokens", ({ state, query }) => page(state.tokens, query));
on("POST", "ORG/api-tokens", ({ state, body }) => {
  const api_token: T.ApiToken = {
    id: id("tok"),
    prefix: "mly_aB3x",
    created_by: state.user.name,
    created_at: Date.now(),
    last_used_at: null,
    expires_at: null,
    ...body,
  };
  state.tokens.push(api_token);
  return { token: "mly_aB3xExampleTokenShownOnce", api_token };
});
on("DELETE", "ORG/api-tokens/*", ({ state, params }) => remove(state.tokens, params[0]));
on(
  "GET",
  "ORG/audit-log",
  ({ state, query }) => (
    admin(state),
    page(
      state.audit.filter(
        (a) =>
          a.action.includes(query.get("action") ?? "") &&
          a.actor.toLowerCase().includes((query.get("actor") ?? "").toLowerCase()),
      ),
      query,
    )
  ),
);

// Monitors
on("GET", "ORG/monitors", ({ state, query }) => {
  const q = (query.get("q") ?? "").toLowerCase();
  const is = (key: string, value: unknown) => !query.get(key) || query.get(key) === value;
  return page(
    state.monitors.filter(
      (m) =>
        is("status", m.status) &&
        is("kind", m.spec.type) &&
        is("group", m.group_id) &&
        (!query.get("tag") || m.tags.includes(query.get("tag") as string)) &&
        m.name.toLowerCase().includes(q),
    ),
    query,
  );
});
on("POST", "ORG/monitors", (c) => {
  editor(c.state);
  if (!c.body.name?.trim()) throw invalid("name", "is required");
  if (c.body.spec.type === "http" && /reject/.test(c.body.spec.url))
    throw invalid("spec.url", "is not allowed by the network policy");
  const monitor: T.Monitor = {
    id: id("mon"),
    org_id: "org_1",
    description: "",
    group_id: null,
    tags: [],
    enabled: true,
    status: "pending",
    status_since: Date.now(),
    last_check_at: null,
    last_latency_ms: null,
    last_message: "",
    last_details: null,
    created_at: Date.now(),
    updated_at: Date.now(),
    ...c.body,
    settings: { ...defaultSettings(), ...c.body.settings },
  };
  c.state.monitors.push(monitor);
  c.push({ type: "changed", collection: "monitors", id: monitor.id });
  return monitor.spec.type === "heartbeat"
    ? {
        monitor,
        heartbeat_token: "mhb_Zk81ExampleTokenShownOnce",
        signing_secret: "mhs_ExampleSigningSecret",
      }
    : { monitor };
});
on("POST", "ORG/monitors/test", ({ body }) =>
  /down|reject/.test(JSON.stringify(body.spec))
    ? { status: "down", latency_ms: null, message: "Connection refused", failure: "connect" }
    : {
        status: "up",
        latency_ms: 134.2,
        message: "200 OK",
        failure: null,
        details: { status_code: 200, ip: "203.0.113.20", cert_expires_at: Date.now() + 61 * DAY },
      },
);
on("POST", "ORG/monitors/detect-provider", ({ body }) =>
  /northbeam/.test(body.host)
    ? { provider_id: "hetzner", evidence: "203.0.113.20 belongs to AS24940 (Hetzner Online GmbH)" }
    : { provider_id: null, evidence: "No known provider announces this address." },
);
on("GET", "ORG/monitors/*", ({ state, params }) => find(state.monitors, params[0]));
on("PATCH", "ORG/monitors/*", (c) => {
  editor(c.state);
  const monitor = Object.assign(find(c.state.monitors, c.params[0]), c.body, { updated_at: Date.now() });
  c.push({ type: "changed", collection: "monitors", id: monitor.id });
  return monitor;
});
on("DELETE", "ORG/monitors/*", (c) => {
  editor(c.state);
  remove(c.state.monitors, c.params[0]);
  c.push({ type: "changed", collection: "monitors", id: c.params[0] });
});
const setPaused = (paused: boolean) => (c: Context) => {
  editor(c.state);
  const m = find(c.state.monitors, c.params[0]);
  Object.assign(m, { enabled: !paused, status: paused ? "paused" : "pending", status_since: Date.now() });
  c.push({ type: "changed", collection: "monitors", id: m.id });
  return m;
};
on("POST", "ORG/monitors/*/pause", setPaused(true));
on("POST", "ORG/monitors/*/resume", setPaused(false));
on("POST", "ORG/monitors/*/check", (c) => {
  const m = find(c.state.monitors, c.params[0]);
  m.last_check_at = Date.now();
  c.push({
    type: "monitor_result",
    monitor_id: m.id,
    location: "server",
    at: Date.now(),
    status: m.status,
    check: m.status === "down" ? "down" : "up",
    latency_ms: m.last_latency_ms,
    message: m.last_message,
  });
});
on("GET", "ORG/monitors/*/locations", ({ state, params, query }) => {
  const m = find(state.monitors, params[0]);
  return page(
    m.settings.locations.map((location, i) => ({
      location,
      location_name: state.agents.find((a) => a.id === location)?.name ?? "Main server",
      status: m.status,
      consecutive_failures: m.status === "down" ? 14 - i : 0,
      consecutive_successes: m.status === "down" ? 0 : 4100 + i * 13,
      last_check_at: m.last_check_at,
      last_latency_ms: m.last_latency_ms && m.last_latency_ms * (1 + i * 0.6),
      last_message: m.last_message,
    })),
    query,
  );
});
on("GET", "ORG/monitors/*/results", ({ state, params, query }) => {
  const m = find(state.monitors, params[0]);
  const items = Array.from({ length: 120 }, (_, i): T.CheckResult => {
    const at = (m.last_check_at ?? Date.now()) - i * m.settings.interval_secs * 1000;
    const down = m.status === "down" && at >= m.status_since;
    return {
      monitor_id: m.id,
      location: m.settings.locations[i % m.settings.locations.length],
      at,
      status: down ? "down" : "up",
      latency_ms: down ? null : (state.base[m.id] || 80) * (1 + ((i * 37) % 23) / 60),
      message: down ? "Connection timed out after 10 s" : "200 OK",
      failure: down ? "timeout" : null,
      details: null,
    };
  });
  return page(
    items.filter(
      (r) =>
        (!query.get("status") || r.status === query.get("status")) &&
        (!query.get("location") || r.location === query.get("location")),
    ),
    query,
  );
});
on("GET", "ORG/monitors/*/series", ({ state, params, query }) => {
  const from = Number(query.get("from"));
  const to = Number(query.get("to"));
  const bucket_ms = [MIN, 5 * MIN, 15 * MIN, HOUR, 6 * HOUR, DAY].find((b) => (to - from) / b <= 400) ?? DAY;
  return { bucket_ms, points: series(state, params[0], from, to, bucket_ms) };
});
on("GET", "ORG/monitors/*/uptime", ({ state, params }) =>
  Object.fromEntries([1, 7, 30, 90].map((d) => [d, stats(state, params[0], d)])),
);
on("GET", "ORG/monitors/*/days", ({ state, params, query }) =>
  dayBars(state, params[0], Number(query.get("days") ?? 90)),
);
on("GET", "ORG/monitors/*/periods", ({ state, params, query }) => {
  const m = find(state.monitors, params[0]);
  const list: T.StatusPeriod[] = [
    {
      monitor_id: m.id,
      status: m.status,
      started_at: m.status_since,
      ended_at: null,
      reason: m.last_message,
      provider_incident_id: m.id === "mon_api" ? "pin_1" : null,
    },
  ];
  let end = m.status_since;
  for (let i = 0; i < 9; i++) {
    const down = i % 2 === 1;
    const start = end - (down ? (3 + i * 7) * MIN : (2 + i) * DAY);
    list.push({
      monitor_id: m.id,
      status: down ? (i === 5 ? "degraded" : "down") : "up",
      started_at: start,
      ended_at: end,
      reason: down ? ["Connection refused", "Status 502", "Timeout"][i % 3] : "",
      provider_incident_id: null,
    });
    end = start;
  }
  return page(list, query);
});
on("GET", "ORG/monitors/*/heartbeats", ({ state, params, query }) =>
  page(
    state.heartbeats.filter((h) => h.monitor_id === params[0]),
    query,
  ),
);
on("GET", "ORG/monitors/*/heartbeat-tokens", ({ state, params, query }) =>
  page(
    state.heartbeatTokens.filter((h) => h.monitor_id === params[0]),
    query,
  ),
);
on("POST", "ORG/monitors/*/heartbeat-tokens", ({ state, params, body }) => {
  for (const t of state.heartbeatTokens)
    if (t.monitor_id === params[0]) t.expires_at = Date.now() + body.grace_secs * 1000;
  const heartbeat_token: T.HeartbeatToken = {
    id: id("hbk"),
    monitor_id: params[0],
    prefix: "mhb_nEw1",
    created_at: Date.now(),
    last_used_at: null,
    expires_at: null,
  };
  state.heartbeatTokens.push(heartbeat_token);
  return { token: "mhb_nEw1ExampleTokenShownOnce", heartbeat_token };
});
on("DELETE", "ORG/monitors/*/heartbeat-tokens/*", ({ state, params }) =>
  remove(state.heartbeatTokens, params[1]),
);
on("POST", "ORG/monitors/*/signing-secret", () => ({ signing_secret: "mhs_NewExampleSigningSecret" }));
on("GET", "ORG/monitors/*/provider-incidents", ({ state, params, query }) => {
  const links = find(state.monitors, params[0]).settings.provider_links.map((l) => l.provider_id);
  return page(
    state.providerIncidents.filter((p) => links.includes(p.provider_id)),
    query,
  );
});
crud(
  "ORG/groups",
  (s) => s.groups,
  (body, s) => ({
    id: id("grp"),
    description: "",
    position: s.groups.length,
    created_at: Date.now(),
    ...body,
  }),
  { collection: "groups" },
);

// Overview and analytics
on("GET", "ORG/overview", ({ state }) => {
  const count = (status: T.MonitorStatus) => state.monitors.filter((m) => m.status === status).length;
  return {
    counts: {
      total: state.monitors.length,
      up: count("up"),
      down: count("down"),
      degraded: count("degraded"),
      pending: count("pending"),
      maintenance: count("maintenance"),
      paused: count("paused"),
    },
    uptime_24h: state.monitors.length ? 99.412 : null,
    uptime_30d: state.monitors.length ? 99.957 : null,
    active_incidents: state.incidents.filter((i) => i.status !== "resolved"),
    events: state.events.slice(0, 20),
    response: state.monitors.length ? series(state, null, Date.now() - DAY, Date.now(), 15 * MIN) : [],
    agents: state.agents,
    announcements: state.providerIncidents.filter((p) => p.state !== "resolved"),
    monitors: state.monitors.map((m) => ({
      id: m.id,
      name: m.name,
      status: m.status,
      latency_ms: m.last_latency_ms,
      bars: hourBars(state, m.id),
    })),
  } satisfies T.Overview;
});
on("GET", "ORG/events", ({ state, query }) =>
  page(
    state.events.filter(
      (e) =>
        (!query.get("kind") || e.kind === query.get("kind")) &&
        (!query.get("monitor") || e.monitor?.id === query.get("monitor")),
    ),
    query,
  ),
);
on("GET", "ORG/analytics", ({ state, query }) => {
  const from = Number(query.get("from"));
  const to = Number(query.get("to"));
  const days = Math.max(1, Math.round((to - from) / DAY));
  const only = query.get("monitor");
  const chosen = state.monitors.filter(
    (m) => (!only || m.id === only) && (!query.get("group") || m.group_id === query.get("group")),
  );
  return {
    total: {
      ...stats(state, only, days),
      uptime_pct: chosen.length ? 99.941 : null,
      downtime_ms: days * 4 * MIN,
      outages: Math.ceil(days / 5),
    },
    previous: {
      ...stats(state, only, days),
      uptime_pct: chosen.length ? 99.874 : null,
      downtime_ms: days * 7 * MIN,
      outages: Math.ceil(days / 3),
      avg_ms: 142,
    },
    mttr_ms: 17 * MIN,
    series: series(state, only, from, to, days <= 2 ? 15 * MIN : days <= 14 ? HOUR : 6 * HOUR),
    monitors: chosen.map((m) => ({
      monitor_id: m.id,
      name: m.name,
      stats: stats(state, m.id, days),
      provider_downtime_ms: m.id === "mon_api" ? 9 * MIN : 0,
    })),
    locations: ["server", ...state.agents.map((a) => a.id)].map((l, i) => ({
      location: l,
      name: state.agents.find((a) => a.id === l)?.name ?? "Main server",
      stats: stats(state, state.monitors[i]?.id ?? null, days),
    })),
    incidents_by_day: Array.from({ length: Math.min(days, 90) }, (_, i) => ({
      date: new Date(to - (Math.min(days, 90) - 1 - i) * DAY).toISOString().slice(0, 10),
      count: [0, 0, 1, 0, 0, 2, 0, 0, 0, 1, 0][i % 11],
    })),
    failures_by_kind: [
      { kind: "timeout", count: 41 },
      { kind: "status", count: 23 },
      { kind: "connect", count: 9 },
      { kind: "missed", count: 3 },
    ],
  } satisfies T.Analytics;
});
on(
  "GET",
  "ORG/analytics/export",
  ({ query }) =>
    new Raw(
      query.get("format") === "json" ? "[]" : "monitor,uptime_pct\nWebsite,99.98\n",
      query.get("format") === "json" ? "application/json" : "text/csv",
      `monitorly-${query.get("dataset")}.${query.get("format")}`,
    ),
);

// Incidents
on("GET", "ORG/incidents", ({ state, query }) => {
  const wanted = query.get("state");
  return page(
    state.incidents.filter(
      (i) =>
        (!wanted || (wanted === "open") === (i.status !== "resolved")) &&
        (!query.get("monitor") || i.monitor_ids.includes(query.get("monitor") as string)),
    ),
    query,
  );
});
on("POST", "ORG/incidents", (c) => {
  editor(c.state);
  const at = Date.now();
  const { message, notify_subscribers: _, ...rest } = c.body;
  const incident: T.Incident = {
    id: id("inc"),
    origin: "manual",
    cause: "",
    started_at: at,
    acknowledged_at: null,
    acknowledged_by: null,
    resolved_at: null,
    created_at: at,
    ...rest,
    updates: [{ id: id("inu"), status: rest.status, message, public: true, author: c.state.user.name, at }],
  };
  c.state.incidents.unshift(incident);
  c.push({ type: "changed", collection: "incidents", id: incident.id });
  return incident;
});
on("GET", "ORG/incidents/*", ({ state, params }) => find(state.incidents, params[0]));
on(
  "PATCH",
  "ORG/incidents/*",
  ({ state, params, body }) => (editor(state), Object.assign(find(state.incidents, params[0]), body)),
);
on("DELETE", "ORG/incidents/*", ({ state, params }) => (editor(state), remove(state.incidents, params[0])));
on("POST", "ORG/incidents/*/updates", (c) => {
  editor(c.state);
  const incident = find(c.state.incidents, c.params[0]);
  const at = Date.now();
  incident.updates.unshift({
    id: id("inu"),
    status: c.body.status,
    message: c.body.message,
    public: c.body.public,
    author: c.state.user.name,
    at,
  });
  incident.status = c.body.status;
  incident.resolved_at = c.body.status === "resolved" ? at : null;
  c.push({ type: "changed", collection: "incidents", id: incident.id });
  return incident;
});
on("POST", "ORG/incidents/*/acknowledge", (c) => {
  editor(c.state);
  c.push({ type: "changed", collection: "incidents", id: c.params[0] });
  return Object.assign(find(c.state.incidents, c.params[0]), {
    acknowledged_at: Date.now(),
    acknowledged_by: c.state.user.name,
  });
});
crud(
  "ORG/maintenance",
  (s) => s.maintenance,
  (body) => ({ id: id("mnt"), status: "scheduled", created_at: Date.now(), ...body }),
  { collection: "maintenance" },
);

// Notifications
const field = (
  name: string,
  label: string,
  type: T.ChannelField["type"],
  extra: Partial<T.ChannelField> = {},
): T.ChannelField => ({ name, label, type, required: true, sensitive: false, help: "", ...extra });
const secret = (name: string, label: string, help: string) =>
  field(name, label, "password", { sensitive: true, help });
const optional = (name: string, label: string, help: string) =>
  field(name, label, "text", { required: false, help });
const kind = (kind: string, name: string, description: string, fields: T.ChannelField[]) => ({
  kind,
  name,
  description,
  fields,
});
on(
  "GET",
  "ORG/channel-kinds",
  () =>
    [
      kind("email", "Email", "Sends an email through the mail server set up for this instance.", [
        field("to", "Recipients", "list", { help: "Up to 20 email addresses." }),
      ]),
      kind("discord", "Discord", "Posts to a Discord channel.", [
        secret("webhook_url", "Webhook URL", "In Discord: Edit channel, Integrations, Webhooks."),
        optional("mention", "Mention", "Optional. A role ID, user:ID for a person, or @here or @everyone."),
      ]),
      kind("slack", "Slack", "Posts to a Slack channel.", [
        secret("webhook_url", "Webhook URL", "In your Slack app: Incoming Webhooks, Add new webhook."),
        optional(
          "mention",
          "Mention",
          "Optional. here, channel, a user ID (U...) or a user group ID (S...).",
        ),
      ]),
      kind("teams", "Microsoft Teams", "Posts a card to a Teams channel or chat.", [
        secret("webhook_url", "Workflow URL", "In Teams: Workflows, then the template for webhook requests."),
      ]),
      kind("telegram", "Telegram", "Sends a message from a Telegram bot.", [
        secret("bot_token", "Bot token", "Given by @BotFather when you create the bot."),
        field("chat_id", "Chat ID", "text", { help: "A number, or @name for a public channel." }),
        field("silent", "Deliver silently", "bool", { required: false, default: false }),
      ]),
      kind("mattermost", "Mattermost", "Posts to a Mattermost channel.", [
        secret("webhook_url", "Webhook URL", "In Mattermost: Integrations, Incoming webhooks."),
      ]),
      kind("ntfy", "ntfy", "Pushes to phones and desktops through ntfy.", [
        field("server_url", "Server", "text", { required: false, default: "https://ntfy.sh" }),
        field("topic", "Topic", "text", { help: "Choose a name that is hard to guess." }),
      ]),
      kind("gotify", "Gotify", "Pushes through your own Gotify server.", [
        field("server_url", "Server", "text", { help: "For example https://gotify.example.com." }),
        secret("token", "Application token", "In Gotify: Apps, Create application."),
      ]),
      kind("pushover", "Pushover", "Pushes to phones and desktops through Pushover.", [
        secret("token", "API token", "The token of an application you create at pushover.net."),
        secret("user_key", "User or group key", "Shown on your Pushover dashboard."),
      ]),
      kind("pagerduty", "PagerDuty", "Opens and resolves PagerDuty alerts.", [
        secret("routing_key", "Integration key", "From an Events API v2 integration of your service."),
        field("region", "Region", "select", { required: false, options: ["us", "eu"], default: "us" }),
      ]),
      kind("webhook", "Webhook", "Posts the event as JSON to your own endpoint.", [
        field("url", "URL", "text", { help: "Receives a POST request for every alert." }),
        { ...secret("signing_secret", "Signing secret", "Optional. Signs each request."), required: false },
      ]),
      kind(
        "http",
        "Custom HTTP request",
        "Sends a request you define, for services without their own channel.",
        [
          field("method", "Method", "select", { options: ["POST", "PUT", "GET"], default: "POST" }),
          field("url", "URL", "text"),
          field("body", "Body", "textarea", { required: false }),
        ],
      ),
    ] satisfies T.ChannelKind[],
);
on("POST", "ORG/channels/test", ({ body }) =>
  /bad/.test(JSON.stringify(body.config))
    ? { ok: false, message: "The endpoint answered with status 404." }
    : { ok: true, message: "Test message delivered." },
);
on("POST", "ORG/channels/*/test", ({ params }) =>
  params[0] === "chn_3"
    ? { ok: false, message: "The endpoint answered with status 500." }
    : { ok: true, message: "Test message delivered." },
);
crud(
  "ORG/channels",
  (s) => s.channels,
  (body) => ({
    id: id("chn"),
    enabled: true,
    allow_private: false,
    created_at: Date.now(),
    last_success_at: null,
    last_error: null,
    ...body,
  }),
  { collection: "channels" },
);
crud(
  "ORG/rules",
  (s) => s.rules,
  (body) => ({ id: id("rul"), enabled: true, created_at: Date.now(), ...body }),
  { collection: "rules" },
);
on("GET", "ORG/deliveries", ({ state, query }) =>
  page(
    state.deliveries.filter(
      (d) =>
        (!query.get("status") || d.status === query.get("status")) &&
        (!query.get("channel") || d.channel_id === query.get("channel")),
    ),
    query,
  ),
);
on("POST", "ORG/deliveries/*/retry", (c) => {
  Object.assign(find(c.state.deliveries, c.params[0]), { status: "pending", last_error: null });
  c.push({ type: "changed", collection: "deliveries", id: c.params[0] });
});

crud<T.SavedTheme>(
  "ORG/themes",
  (s) => s.themes,
  (body) => ({
    id: id("thm"),
    name: body.name,
    theme: { ...defaultTheme(), ...body.theme },
    created_at: Date.now(),
    updated_at: Date.now(),
  }),
  { collection: "themes" },
);

// Status pages
crud<T.StatusPage>(
  "ORG/status-pages",
  (s) => s.statusPages,
  (body, s) => {
    if (s.statusPages.some((p) => p.slug === body.slug)) throw invalid("slug", "is already taken");
    return {
      id: id("stp"),
      name: body.name,
      slug: body.slug,
      custom_domain: null,
      domain_verified: false,
      domain_token: "mly-verify-22",
      access: "public",
      indexable: true,
      draft: layout(body.monitor_ids ?? [], body.name),
      draft_updated_at: Date.now(),
      published_version: null,
      published_at: null,
      has_unpublished_changes: true,
      subscriber_count: 0,
      created_at: Date.now(),
    };
  },
  { collection: "status_pages" },
);
on("PUT", "ORG/status-pages/*/draft", ({ state, params, body }) => {
  editor(state);
  const p = find(state.statusPages, params[0]);
  if (body.base_updated_at !== p.draft_updated_at)
    throw new HttpError(409, "conflict", "Someone else changed this page in the meantime.");
  Object.assign(p, { draft: body.layout, draft_updated_at: Date.now(), has_unpublished_changes: true });
  return { draft_updated_at: p.draft_updated_at };
});
const escape = (text: unknown) => String(text ?? "").replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
on("POST", "ORG/status-pages/*/preview", ({ state, body }) => {
  const l = body.layout;
  const block = (b: any) => {
    const p = b.props;
    const names = (p.monitors ?? [])
      .map((m: any) => m.label || state.monitors.find((x) => x.id === (m.id ?? m))?.name)
      .filter(Boolean);
    return `<div data-block="${escape(b.id)}" style="padding:12px 0"><h2>${escape(p.title ?? p.text ?? p.label ?? p.markdown ?? b.type)}</h2>${names.map((n: string) => `<p>${escape(n)}</p>`).join("")}</div>`;
  };
  const html = l.sections
    .map(
      (s: any) =>
        `<section data-section="${escape(s.id)}" style="display:flex;gap:24px">${s.columns.map((c: any) => `<div data-column="${escape(c.id)}" style="flex:${c.span}">${c.blocks.map(block).join("")}</div>`).join("")}</section>`,
    )
    .join("");
  return new Raw(
    `<!doctype html><meta charset="utf-8"><title>${escape(l.settings.title)}</title><body style="font-family:system-ui;max-width:${Number(l.theme.width)}px;margin:32px auto;padding:0 16px">${html}`,
    "text/html",
  );
});
on("POST", "ORG/status-pages/*/publish", ({ state, params, body }) => {
  editor(state);
  const p = find(state.statusPages, params[0]);
  const list = (state.versions[p.id] ??= []);
  const version: T.StatusPageVersion = {
    version: (list[0]?.version ?? 0) + 1,
    note: body.note ?? "",
    author: state.user.name,
    created_at: Date.now(),
    layout: p.draft,
  };
  list.unshift(version);
  Object.assign(p, {
    published_version: version.version,
    published_at: version.created_at,
    has_unpublished_changes: false,
  });
  return version;
});
on("POST", "ORG/status-pages/*/unpublish", ({ state, params }) =>
  Object.assign(find(state.statusPages, params[0]), {
    published_version: null,
    published_at: null,
    has_unpublished_changes: true,
  }),
);
on("GET", "ORG/status-pages/*/versions", ({ state, params, query }) =>
  page(
    (state.versions[params[0]] ?? []).map(({ layout: _, ...v }) => v),
    query,
  ),
);
on("GET", "ORG/status-pages/*/versions/*", ({ state, params }) =>
  state.versions[params[0]]?.find((v) => v.version === Number(params[1])),
);
on("POST", "ORG/status-pages/*/versions/*/restore", ({ state, params }) =>
  Object.assign(find(state.statusPages, params[0]), {
    draft: state.versions[params[0]].find((v) => v.version === Number(params[1]))?.layout,
    draft_updated_at: Date.now(),
    has_unpublished_changes: true,
  }),
);
on("POST", "ORG/status-pages/*/verify-domain", () => ({
  verified: false,
  message: "No TXT record was found at _monitorly.status.northbeam.example.",
}));
on("GET", "ORG/status-pages/*/subscribers", ({ state, query }) => page(state.subscribers, query));
on("DELETE", "ORG/status-pages/*/subscribers/*", ({ state, params }) => remove(state.subscribers, params[1]));
crud(
  "ORG/assets",
  (s) => s.assets,
  () => {
    const aid = id("ast");
    return {
      id: aid,
      name: "upload.png",
      content_type: "image/png",
      size: 2048,
      url: `/assets/${aid}`,
      created_at: Date.now(),
    };
  },
);

// Agents, secrets, providers, automations
const publicAgentToken = "mag_ExampleAgentTokenShownOnce";
crud(
  "ORG/agents",
  (s) => s.agents,
  (body) => ({
    id: id("agt"),
    enabled: true,
    online: false,
    version: "",
    hostname: "",
    os: "",
    arch: "",
    allowed_kinds: [],
    scripts: [],
    last_ip: "",
    last_seen_at: null,
    last_metrics: null,
    created_at: Date.now(),
    ...body,
  }),
  { guard: admin, collection: "agents", wrap: (agent) => ({ agent, token: publicAgentToken }) },
);
on("POST", "ORG/agents/*/token", () => ({ token: "mag_RotatedExampleToken" }));
on("GET", "ORG/agents/*/metrics", ({ state, params, query }) => {
  const last = find(state.agents, params[0]).last_metrics as T.HostMetrics;
  const from = Number(query.get("from"));
  const to = Number(query.get("to"));
  const step = Math.max(30_000, (to - from) / 300);
  return Array.from({ length: Math.floor((to - from) / step) }, (_, i): T.HostMetrics => {
    const wave = Math.sin(i / 24) + Math.sin(i / 7) * 0.4;
    return {
      ...last,
      at: Math.round(from + i * step),
      cpu_pct: Math.max(2, last.cpu_pct + wave * 14),
      memory_used: last.memory_used + wave * 1.2e9,
      load1: Math.max(0.1, 2.4 + wave),
      net_rx_bps: 3.2e6 * (1.4 + wave * 0.6),
      net_tx_bps: 7.9e6 * (1.3 + Math.sin(i / 15) * 0.5),
    };
  });
});
on("GET", "ORG/secrets", ({ state, query }) => (admin(state), page(state.secrets, query)));
crud(
  "ORG/secrets",
  (s) => s.secrets,
  ({ value: _, ...body }) => ({
    id: id("sec"),
    description: "",
    source: "value",
    monitor_id: null,
    version: 1,
    created_at: Date.now(),
    updated_at: Date.now(),
    last_used_at: null,
    ...body,
  }),
  { guard: admin },
);
on("POST", "ORG/secrets/*/reveal", ({ state, params, body }) => {
  if (body.password !== state.password) throw invalid("password", "is not correct");
  return { value: state.secretValues[params[0]] ?? "example-value" };
});
on("POST", "ORG/providers/test", ({ state, body }) =>
  /bad/.test(body.url)
    ? { ok: false, message: "The feed returned status 404.", items: [] }
    : { ok: true, message: "Found 2 entries.", items: state.providerIncidents.slice(0, 2) },
);
crud(
  "ORG/providers",
  (s) => s.providers,
  ({ url, mapping: _, ...body }) => ({
    id: id("prv"),
    custom: true,
    urls: [url],
    subscribed: true,
    notify: true,
    filters: [],
    last_fetched_at: null,
    last_error: null,
    active_incidents: 0,
    upcoming_maintenance: 0,
    ...body,
  }),
  { collection: "providers" },
);
on("GET", "ORG/provider-incidents", ({ state, query }) => {
  const subscribed = state.providers.filter((p) => p.subscribed).map((p) => p.id);
  return page(
    state.providerIncidents
      .filter(
        (p) =>
          (!query.get("provider") || p.provider_id === query.get("provider")) &&
          (!query.get("state") || p.state === query.get("state")) &&
          (!query.get("kind") || p.kind === query.get("kind")) &&
          (query.get("subscribed") !== "true" || subscribed.includes(p.provider_id)),
      )
      .sort((a, b) => b.starts_at - a.starts_at),
    query,
  );
});
on("POST", "ORG/automations", ({ state, body }) => {
  editor(state);
  const automation: T.Automation = {
    id: id("aut"),
    enabled: true,
    last_run_at: null,
    created_at: Date.now(),
    ...body,
  };
  state.automations.push(automation);
  return automation.config.trigger.kind === "webhook"
    ? { automation, webhook_url: "https://monitor.northbeam.example/api/v1/hooks/whk_example" }
    : { automation };
});
on("PATCH", "ORG/automations/*", ({ state, params, body }) => ({
  automation: Object.assign(find(state.automations, params[0]), body),
}));
crud(
  "ORG/automations",
  (s) => s.automations,
  (body) => body,
);
on("POST", "ORG/automations/*/run", (c) => {
  c.state.runs.unshift({
    id: id("run"),
    automation_id: c.params[0],
    at: Date.now(),
    success: true,
    trigger: `Started by ${c.state.user.name}`,
    steps: [{ kind: "http", ok: true, message: "Status 202" }],
  });
  c.push({ type: "changed", collection: "automations", id: c.params[0] });
});
on("GET", "ORG/automations/*/runs", ({ state, params, query }) =>
  page(
    state.runs.filter((r) => r.automation_id === params[0]),
    query,
  ),
);

// Plugins
on("GET", "/plugins/marketplace", ({ state }) => ({
  plugins: state.marketplace,
  fetched_at: Date.now() - HOUR,
}));
on("POST", "/plugins/inspect", ({ state, body }) => {
  const entry = state.marketplace.find((p) => p.id === body?.marketplace_id) ?? state.marketplace[3];
  return {
    upload_id: `upl_${entry.id}`,
    manifest: {
      ...state.plugins[0].manifest,
      id: entry.id,
      name: entry.name,
      version: entry.versions[0].version,
      description: entry.description,
    },
    trust: entry.verified ? "verified" : "unsigned",
    permissions: permissionsOf(entry),
    compatible: true,
    problems: [],
  } satisfies T.PluginInspection;
});
on("POST", "/plugins/install", ({ state, body }) => {
  const pid = body.upload_id.slice(4);
  const entry = state.marketplace.find((p) => p.id === pid) as T.MarketplaceEntry;
  const known = state.plugins.find((p) => p.id === pid);
  const plugin: T.Plugin = {
    id: pid,
    name: entry.name,
    version: entry.versions[0].version,
    description: entry.description,
    author: entry.author,
    enabled: true,
    trust: entry.verified ? "verified" : "unsigned",
    manifest: { ...state.plugins[0].manifest, id: pid, name: entry.name },
    settings: {},
    last_error: null,
    installed_at: Date.now(),
    ...known,
    ...{ granted: body.granted, updated_at: Date.now() },
  };
  plugin.version = entry.versions[0].version;
  state.plugins = [...state.plugins.filter((p) => p.id !== pid), plugin];
  return plugin;
});
on("GET", "/plugins/*/logs", ({ query }) =>
  page(
    [
      { at: Date.now() - MIN, level: "info", message: "Read 2 printers in 412 ms" },
      { at: Date.now() - 6 * MIN, level: "warn", message: "Printer hall-2 answered slowly (3.1 s)" },
      { at: Date.now() - 2 * HOUR, level: "error", message: "Printer hall-2: connection refused" },
    ],
    query,
  ),
);
crud(
  "/plugins",
  (s) => s.plugins,
  (body) => body,
  { guard: (s) => need(s, "owner") },
);
on("GET", "ORG/widgets", ({ state }) =>
  state.monitors.length
    ? [
        {
          plugin_id: "monitorly.weather",
          widget: "levels",
          title: "Printer supplies",
          output: {
            nodes: [
              {
                type: "group",
                direction: "row",
                children: [
                  { type: "stat", label: "Pages today", value: "1,284" },
                  {
                    type: "stat",
                    label: "Devices",
                    value: "4",
                    detail: "1 needs attention",
                    tone: "degraded",
                  },
                ],
              },
              { type: "progress", label: "Black toner, office", value: 64, tone: "up" },
              { type: "progress", label: "Black toner, hall 2", value: 9, tone: "degraded" },
              {
                type: "sparkline",
                label: "Pages per hour",
                points: [4, 9, 22, 61, 80, 74, null, 66, 90, 71, 40],
                unit: "pages",
              },
            ],
          },
        },
      ]
    : [],
);
on("POST", "ORG/plugins/*/sources/*", () => ({
  columns: ["Printer", "Cartridge", "Level", "Original"],
  rows: [
    ["hall-1", "Black", 62, true],
    ["hall-2", "Black", 8, false],
  ],
}));
on("GET", "ORG/monitor-kinds", ({ state }) =>
  state.plugins
    .filter((p) => p.enabled)
    .flatMap((p) =>
      (p.manifest.capabilities as T.JsonObject[])
        .filter((c) => c.type === "monitor")
        .map((c) => ({
          plugin_id: p.id,
          name: c.name,
          description: c.description,
          config_schema: c.config_schema,
        })),
    ),
);

// Instance administration
on("GET", "/admin/settings", ({ state }) => state.settings);
on("PATCH", "/admin/settings", ({ state, body }) => Object.assign(state.settings, body));
on("POST", "/admin/settings/test-email", ({ body }) => ({ ok: true, message: `Sent to ${body.to}.` }));
on("GET", "/admin/users", ({ state, query }) => page(state.users, query));
on("PATCH", "/admin/users/*", ({ state, params, body }) => Object.assign(find(state.users, params[0]), body));
on(
  "GET",
  "/admin/system",
  ({ state }) =>
    ({
      version: "0.1.0",
      uptime_secs: 9 * 86400 + 4200,
      database: { type: "postgres", version: "PostgreSQL 18.1", size_bytes: 412e6, ok: true },
      scheduler: { monitors: state.monitors.length, running: 2, queued: 0, lag_ms: 4 },
      writer_queue: 0,
      deliveries_pending: 1,
      agents_online: 2,
      memory_bytes: 71e6,
    }) satisfies T.SystemInfo,
);

const PUBLIC = /^\/(setup|auth)(\/|$)/;

function scenarioOf(request: IncomingMessage) {
  return /(?:^|;\s*)mock_state=([^;]+)/.exec(request.headers.cookie ?? "")?.[1] ?? "default";
}
function stateOf(scenario: string) {
  let state = states.get(scenario);
  if (!state) states.set(scenario, (state = createState(scenario)));
  return state;
}

/** Answers `/api/v1` requests; returns false for everything else. */
export async function handle(request: IncomingMessage, response: ServerResponse): Promise<boolean> {
  const url = new URL(request.url ?? "/", "http://mock");
  if (!url.pathname.startsWith("/api/v1/")) return false;
  const path = url.pathname.slice("/api/v1".length);
  const method = request.method ?? "GET";
  const scenario = scenarioOf(request);
  const state = stateOf(scenario);
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(chunk as Buffer);
  const text = Buffer.concat(chunks).toString();
  const json = (status: number, body: unknown) => {
    response.statusCode = status;
    response.setHeader("content-type", "application/json");
    response.end(body === undefined ? undefined : JSON.stringify(body));
  };
  try {
    if (method !== "GET" && request.headers["x-monitorly-csrf"] !== "1")
      throw new HttpError(403, "forbidden", "The CSRF header is missing.");
    if (state.needsSetup && !path.startsWith("/setup"))
      throw new HttpError(503, "unavailable", "the installation is not finished yet");
    if (!PUBLIC.test(path) && !state.signedIn)
      throw new HttpError(401, "unauthenticated", "Sign in to continue.");
    for (const route of routes) {
      const match = route.method === method ? route.pattern.exec(path) : null;
      if (!match) continue;
      const result = await route.handler({
        state,
        params: match.slice(1),
        query: url.searchParams,
        body: request.headers["content-type"]?.startsWith("application/json") && text ? JSON.parse(text) : {},
        push: (message) => sockets.get(scenario)?.forEach((s) => s.send(message)),
        response,
      });
      if (result instanceof Raw) {
        response.setHeader("content-type", result.type);
        if (result.name) response.setHeader("content-disposition", `attachment; filename="${result.name}"`);
        response.end(result.body);
      } else json(result === undefined ? 204 : 200, result);
      return true;
    }
    throw new HttpError(404, "not_found", `The mock has no route for ${method} ${path}.`);
  } catch (error) {
    if (error instanceof HttpError)
      json(error.status, { error: { code: error.code, message: error.message, fields: error.fields } });
    else {
      console.error(error);
      json(500, { error: { code: "internal", message: "The mock failed. See its console." } });
    }
  }
  return true;
}

export function upgrade(request: IncomingMessage, socket: Duplex) {
  if (!request.url?.startsWith("/api/v1/live")) return;
  const scenario = scenarioOf(request);
  const group = sockets.get(scenario) ?? new Set();
  sockets.set(scenario, group);
  const connection = accept(request, socket, () => {
    clearInterval(timer);
    group.delete(connection);
  });
  group.add(connection);
  // A steady trickle of results, as from a real scheduler.
  let turn = 0;
  const timer = setInterval(() => {
    const active = stateOf(scenario).monitors.filter((m) => m.status === "up" && m.last_latency_ms);
    const m = active[turn++ % Math.max(1, active.length)];
    if (!m) return;
    m.last_check_at = Date.now();
    connection.send({
      type: "monitor_result",
      monitor_id: m.id,
      location: "server",
      at: Date.now(),
      status: "up",
      check: "up",
      latency_ms: m.last_latency_ms,
      message: "200 OK",
    } satisfies T.LiveMessage);
  }, 4000);
}
