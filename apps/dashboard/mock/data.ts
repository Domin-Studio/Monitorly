import { defaultTheme } from "../src/editor/model/schema.ts";
import { defaultHttp, defaultSettings, defaultSpec } from "../src/lib/monitors.ts";
import type * as T from "../src/lib/types.ts";

const SEC = 1000;
const MIN = 60 * SEC;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** Small deterministic generator, so that screenshots stay comparable. */
export function random(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export interface State {
  now: number;
  signedIn: boolean;
  needsSetup: boolean;
  totpAsked: boolean;
  user: T.User;
  password: string;
  org: T.Organisation;
  members: T.Member[];
  invitations: T.Invitation[];
  sessions: T.Session[];
  tokens: T.ApiToken[];
  groups: T.MonitorGroup[];
  monitors: T.Monitor[];
  base: Record<string, number>;
  heartbeats: T.HeartbeatRecord[];
  heartbeatTokens: T.HeartbeatToken[];
  agents: T.Agent[];
  secrets: T.Secret[];
  secretValues: Record<string, string>;
  incidents: T.Incident[];
  maintenance: T.Maintenance[];
  channels: T.NotificationChannel[];
  rules: T.NotificationRule[];
  deliveries: T.Delivery[];
  statusPages: T.StatusPage[];
  versions: Record<string, T.StatusPageVersion[]>;
  subscribers: T.Subscriber[];
  assets: T.Asset[];
  themes: T.SavedTheme[];
  providers: T.Provider[];
  providerIncidents: T.ProviderIncident[];
  plugins: T.Plugin[];
  marketplace: T.MarketplaceEntry[];
  automations: T.Automation[];
  runs: T.AutomationRun[];
  audit: T.AuditEntry[];
  events: T.MonitorlyEvent[];
  users: T.User[];
  settings: T.InstanceSettings;
}

let serial = 1;
export const id = (prefix: string) => `${prefix}_${(serial++).toString(16).padStart(8, "0")}`;

export function layout(monitors: string[], name: string): T.JsonObject {
  const style = {
    background: { kind: "none" },
    color: "",
    align: "left",
    padding_y: 0,
    padding_x: 0,
    margin_bottom: 24,
    width: "content",
    frame: "none",
    hide_on: [],
  };
  const palette = (dark: boolean) => ({
    background: dark ? "#0f1416" : "#f7f8f8",
    surface: dark ? "#171e21" : "#ffffff",
    text: dark ? "#e8eded" : "#14191c",
    muted: dark ? "#93a1a6" : "#5b666c",
    border: dark ? "#29343a" : "#dfe4e6",
    accent: dark ? "#93a5ff" : "#2f4de0",
    up: dark ? "#3fb87f" : "#1a8754",
    degraded: dark ? "#e0a63f" : "#b7791f",
    down: dark ? "#ee6a5f" : "#c8372d",
    maintenance: dark ? "#9fb0c4" : "#5f7085",
  });
  const block = (n: string, type: string, props: T.JsonObject) => ({ id: `blk_${n}`, style, type, props });
  return {
    version: 1,
    theme: {
      mode: "auto",
      colors: palette(false),
      colors_dark: palette(true),
      font_body: "system",
      font_heading: "system",
      font_size: 16,
      radius: 8,
      width: 880,
      surface_style: "outlined",
      background: { kind: "none" },
    },
    settings: {
      title: name,
      description: "",
      favicon: "",
      social_image: "",
      custom_css: "",
      language: "en",
      timezone: "UTC",
      hide_powered_by: false,
    },
    sections: [
      {
        id: "sec_1",
        name: "Header",
        style,
        columns: [
          {
            id: "col_1",
            span: 12,
            blocks: [
              block("1", "header", {
                logo: "",
                logo_dark: "",
                logo_height: 36,
                title: name,
                links: [],
                show_subscribe: true,
              }),
              block("2", "overall_status", {
                variant: "banner",
                text_up: "",
                text_degraded: "",
                text_down: "",
                text_maintenance: "",
                show_updated: true,
              }),
            ],
          },
        ],
      },
      {
        id: "sec_2",
        name: "Services",
        style,
        columns: [
          {
            id: "col_2",
            span: 12,
            blocks: [
              block("3", "monitor_list", {
                title: "Services",
                monitors: monitors.map((m) => ({ id: m, label: "", description: "" })),
                show_bars: true,
                days: 90,
                show_uptime: true,
                show_latency: false,
                density: "comfortable",
              }),
              block("4", "incident_history", { title: "Past incidents", days: 14, show_empty_days: false }),
            ],
          },
        ],
      },
    ],
  };
}

export function createState(scenario: string): State {
  const now = Date.now();
  const rnd = random(42);
  const has = (word: string) => scenario.split("-").includes(word);
  const role: T.Role = has("viewer") ? "viewer" : has("editor") ? "editor" : has("admin") ? "admin" : "owner";
  const user: T.User = {
    id: "usr_1",
    email: "mara@northbeam.example",
    name: "Mara Lindqvist",
    email_verified: true,
    totp_enabled: has("totp"),
    instance_admin: role === "owner",
    disabled: false,
    timezone: "Europe/Berlin",
    created_at: now - 210 * DAY,
    last_login_at: now - 3 * HOUR,
  };
  const org: T.Organisation = {
    id: "org_1",
    name: "Northbeam",
    slug: "northbeam",
    created_at: now - 210 * DAY,
    role,
    settings: {
      raw_retention_days: 14,
      hourly_retention_days: 120,
      daily_retention_days: 1100,
      auto_incidents: true,
      auto_incident_delay_secs: 120,
      auto_resolve_incidents: true,
      auto_incident_severity: "major",
      overview_layout: null,
      dashboard_theme: "",
    },
  };
  const groups: T.MonitorGroup[] = [
    ["grp_web", "Customer-facing", "Everything customers open directly"],
    ["grp_int", "Internal services", "APIs and data stores"],
    ["grp_infra", "Infrastructure", ""],
  ].map(([gid, name, description], position) => ({
    id: gid,
    name,
    description,
    position,
    created_at: now - 200 * DAY,
  }));

  const monitors: T.Monitor[] = [];
  const base: Record<string, number> = {};
  const add = (
    mid: string,
    name: string,
    spec: T.CheckSpec,
    group_id: string | null,
    latency: number | null,
    extra: Partial<T.Monitor> = {},
    settings: Partial<T.MonitorSettings> = {},
  ) => {
    base[mid] = latency ?? 0;
    monitors.push({
      id: mid,
      org_id: "org_1",
      name,
      description: "",
      group_id,
      tags: [],
      spec,
      settings: { ...defaultSettings(), ...settings },
      enabled: true,
      status: "up",
      status_since: now - Math.round((5 + rnd() * 60) * DAY),
      last_check_at: now - Math.round(rnd() * 55 * SEC),
      last_latency_ms: latency,
      last_message: spec.type === "http" ? "200 OK" : "Reachable",
      last_details: null,
      created_at: now - 190 * DAY,
      updated_at: now - 12 * DAY,
      ...extra,
    });
  };
  const http = (url: string): T.CheckSpec => ({ type: "http", ...defaultHttp(url) });
  if (!has("empty")) {
    add(
      "mon_site",
      "Website",
      http("https://northbeam.example/"),
      "grp_web",
      142,
      {
        tags: ["production"],
        last_details: { status_code: 200, cert_expires_at: now + 61 * DAY, ip: "203.0.113.20" },
      },
      {
        locations: ["server", "agt_fra", "agt_ash"],
        provider_links: [{ provider_id: "cloudflare", components: ["Frankfurt"] }],
      },
    );
    add(
      "mon_api",
      "API gateway",
      {
        type: "http",
        ...defaultHttp("https://api.northbeam.example/v2/health"),
        headers: [{ name: "Authorization", value: "{{secret:API_HEALTH_TOKEN}}", sensitive: true }],
        assertions: [{ source: "json", path: "status", op: "equals", value: "ok" }],
      },
      "grp_web",
      88,
      {
        tags: ["production", "tier-1"],
        status: "down",
        status_since: now - 14 * MIN,
        last_latency_ms: null,
        last_message: "Connection timed out after 10 s",
        description: "Public REST API behind the load balancer. Runbook: wiki/api-gateway.",
      },
      {
        locations: ["server", "agt_fra", "agt_ash"],
        latency_warn_ms: 400,
        provider_links: [{ provider_id: "hetzner", components: [] }],
      },
    );
    add(
      "mon_checkout",
      "Checkout flow",
      {
        type: "steps",
        steps: [
          {
            name: "Sign in",
            request: {
              ...defaultHttp("https://shop.northbeam.example/api/login"),
              method: "POST",
              body: '{"user":"probe"}',
            },
            extract: [{ var: "TOKEN", source: "json", path: "token" }],
          },
          {
            name: "Create basket",
            request: {
              ...defaultHttp("https://shop.northbeam.example/api/basket"),
              auth: { kind: "bearer", token: "{{var:TOKEN}}" },
            },
            extract: [],
          },
        ],
      },
      "grp_web",
      612,
      {
        status: "degraded",
        status_since: now - 52 * MIN,
        last_latency_ms: 1840,
        last_message: "Slower than 1,500 ms",
        tags: ["production", "tier-1"],
      },
      { latency_warn_ms: 1500, interval_secs: 300 },
    );
    add("mon_docs", "Documentation", http("https://docs.northbeam.example/"), "grp_web", 96, {
      tags: ["production"],
    });
    add(
      "mon_cert",
      "Certificate, *.northbeam.example",
      { ...defaultSpec("tls"), host: "northbeam.example" },
      "grp_web",
      41,
      { last_message: "Valid for 61 days", last_details: { cert_expires_at: now + 61 * DAY, issuer: "R11" } },
      { interval_secs: 21600 },
    );
    add(
      "mon_domain",
      "northbeam.example registration",
      { ...defaultSpec("domain"), domain: "northbeam.example" },
      "grp_web",
      320,
      { last_message: "Expires in 214 days", last_details: { domain_expires_at: now + 214 * DAY } },
      { interval_secs: 86400 },
    );
    add(
      "mon_pg",
      "Primary database",
      { ...defaultSpec("database"), url: "{{secret:mon_pg.url}}", query: "select 1" },
      "grp_int",
      4.2,
      { tags: ["production", "tier-1"] },
      { locations: ["agt_fra"] },
    );
    add(
      "mon_redis",
      "Session cache",
      { ...defaultSpec("database"), engine: "redis", url: "{{secret:mon_redis.url}}" },
      "grp_int",
      1.1,
      {},
      { locations: ["agt_fra"] },
    );
    add(
      "mon_smtp",
      "Outgoing mail",
      { ...defaultSpec("tcp"), host: "mail.northbeam.example", port: 587 },
      "grp_int",
      23,
    );
    add(
      "mon_ws",
      "Realtime updates",
      { ...defaultSpec("websocket"), url: "wss://rt.northbeam.example/socket" },
      "grp_int",
      64,
    );
    add(
      "mon_dns",
      "Name servers",
      {
        ...defaultSpec("dns"),
        name: "northbeam.example",
        record: "NS",
        expected: ["ns1.dnsprovider.example"],
      },
      "grp_infra",
      18,
    );
    add("mon_edge", "Edge router", { ...defaultSpec("ping"), host: "198.51.100.1" }, "grp_infra", 9.4, {
      status: "maintenance",
      status_since: now - 25 * MIN,
    });
    add(
      "mon_host",
      "fra-app-01",
      { ...defaultSpec("system") },
      "grp_infra",
      null,
      { last_message: "CPU 38%, memory 61%, disk 54%" },
      { locations: ["agt_fra"] },
    );
    add(
      "mon_worker",
      "Queue worker container",
      { ...defaultSpec("docker"), container: "queue-worker" },
      "grp_infra",
      null,
      { last_message: "Running, healthy" },
      { locations: ["agt_fra"] },
    );
    add("mon_stage", "Staging", http("https://staging.northbeam.example/"), null, 230, {
      enabled: false,
      status: "paused",
      status_since: now - 6 * DAY,
      tags: ["staging"],
    });
    add(
      "mon_backup",
      "Nightly database backup",
      {
        ...defaultSpec("heartbeat"),
        cron: "0 2 * * *",
        timezone: "Europe/Berlin",
        grace_secs: 1800,
        max_runtime_secs: 3600,
        require_signature: true,
      },
      "grp_infra",
      null,
      { last_message: "Finished in 6 min 12 s", last_check_at: now - 7 * HOUR },
    );
    add(
      "mon_invoice",
      "Invoice export",
      { ...defaultSpec("heartbeat"), interval_secs: 3600, grace_secs: 300 },
      "grp_int",
      null,
      {
        status: "down",
        status_since: now - 3 * HOUR,
        last_message: "No heartbeat since 11:00",
        last_check_at: now - 4 * HOUR,
      },
    );
    add(
      "mon_cleanup",
      "Temp file cleanup",
      { ...defaultSpec("heartbeat"), interval_secs: 86400, grace_secs: 3600 },
      null,
      null,
      { status: "pending", last_message: "", last_check_at: null },
    );
  }

  const metrics = (at: number, k: number): T.HostMetrics => ({
    at,
    cpu_pct: 38 + k,
    memory_used: 19.6e9,
    memory_total: 32e9,
    swap_used: 0.2e9,
    swap_total: 4e9,
    load1: 2.4,
    net_rx_bps: 3.2e6,
    net_tx_bps: 7.9e6,
    uptime_secs: 41 * 86400,
    disks: [
      { mount: "/", used: 41e9, total: 80e9 },
      { mount: "/var/lib/postgresql", used: 312e9, total: 500e9 },
    ],
  });
  const agents: T.Agent[] = has("empty")
    ? []
    : [
        ["agt_fra", "fra-app-01", "Frankfurt", true, "linux", 0],
        ["agt_ash", "ash-probe", "Ashburn", true, "linux", -21],
        ["agt_syd", "syd-probe", "Sydney", false, "linux", -30],
      ].map(([aid, name, location, online, os, k]) => ({
        id: aid as string,
        name: name as string,
        location: location as string,
        enabled: true,
        online: online as boolean,
        version: "0.1.0",
        hostname: name as string,
        os: os as string,
        arch: "x86_64",
        allowed_kinds: [
          "http",
          "tcp",
          "ping",
          "dns",
          "tls",
          "database",
          ...(aid === "agt_fra" ? ["docker", "system", "process", "script"] : []),
        ],
        scripts: aid === "agt_fra" ? ["check-raid", "queue-depth"] : [],
        last_ip: "203.0.113.41",
        last_seen_at: online ? now - 8 * SEC : now - 5 * HOUR,
        last_metrics: metrics(now - 8 * SEC, k as number),
        created_at: now - 120 * DAY,
      }));

  const incidents: T.Incident[] = has("empty")
    ? []
    : [
        {
          id: "inc_1",
          title: "API gateway is not responding",
          status: "identified",
          severity: "critical",
          origin: "automatic",
          cause: "Connection timed out after 10 s",
          monitor_ids: ["mon_api"],
          status_page_ids: ["stp_1"],
          started_at: now - 14 * MIN,
          acknowledged_at: now - 9 * MIN,
          acknowledged_by: "Mara Lindqvist",
          resolved_at: null,
          created_at: now - 12 * MIN,
          updates: [
            {
              id: "inu_3",
              status: "identified",
              message: "A faulty deployment exhausted the connection pool. We are rolling it back.",
              public: true,
              author: "Mara Lindqvist",
              at: now - 6 * MIN,
            },
            {
              id: "inu_2",
              status: "investigating",
              message: "Only the v2 routes seem affected, checking the last deployment.",
              public: false,
              author: "Tomasz Wrona",
              at: now - 10 * MIN,
            },
            {
              id: "inu_1",
              status: "investigating",
              message: "Requests to the API fail with timeouts from all locations.",
              public: true,
              author: "Monitorly",
              at: now - 12 * MIN,
            },
          ],
        },
        {
          id: "inc_2",
          title: "Invoice export did not run",
          status: "investigating",
          severity: "minor",
          origin: "automatic",
          cause: "No heartbeat since 11:00",
          monitor_ids: ["mon_invoice"],
          status_page_ids: [],
          started_at: now - 3 * HOUR,
          acknowledged_at: null,
          acknowledged_by: null,
          resolved_at: null,
          created_at: now - 3 * HOUR,
          updates: [
            {
              id: "inu_4",
              status: "investigating",
              message: "The hourly job has not reported in.",
              public: false,
              author: "Monitorly",
              at: now - 3 * HOUR,
            },
          ],
        },
        ...[4, 11, 19, 33].map((days, i): T.Incident => ({
          id: `inc_${i + 3}`,
          title: [
            "Slow checkout",
            "Website unreachable from Ashburn",
            "Database failover",
            "Certificate renewal failed",
          ][i],
          status: "resolved",
          severity: (["minor", "major", "critical", "minor"] as const)[i],
          origin: (["manual", "automatic", "manual", "automation"] as const)[i],
          cause: "",
          monitor_ids: [["mon_checkout"], ["mon_site"], ["mon_pg", "mon_api"], ["mon_cert"]][i],
          status_page_ids: ["stp_1"],
          started_at: now - days * DAY,
          acknowledged_at: now - days * DAY + 4 * MIN,
          acknowledged_by: "Tomasz Wrona",
          resolved_at: now - days * DAY + [48, 12, 31, 190][i] * MIN,
          created_at: now - days * DAY,
          updates: [
            {
              id: id("inu"),
              status: "resolved",
              message: "Everything is back to normal.",
              public: true,
              author: "Tomasz Wrona",
              at: now - days * DAY + [48, 12, 31, 190][i] * MIN,
            },
            {
              id: id("inu"),
              status: "investigating",
              message: "We are looking into it.",
              public: true,
              author: "Tomasz Wrona",
              at: now - days * DAY + 3 * MIN,
            },
          ],
        })),
      ];

  const event = (
    kind: T.EventKind,
    at: number,
    title: string,
    message: string,
    severity: T.Severity,
    monitor?: string,
  ): T.MonitorlyEvent => {
    const m = monitors.find((x) => x.id === monitor);
    return {
      id: id("evt"),
      kind,
      org_id: "org_1",
      at,
      severity,
      title,
      message,
      monitor: m
        ? { id: m.id, name: m.name, kind: m.spec.type, target: "", group_id: m.group_id, tags: m.tags }
        : null,
      incident_id: null,
      subject: monitor ?? "org",
      url: null,
      data: null,
    };
  };
  const events = has("empty")
    ? []
    : [
        event(
          "incident.updated",
          now - 6 * MIN,
          "API gateway is not responding: identified",
          "A faulty deployment exhausted the connection pool.",
          "info",
          "mon_api",
        ),
        event(
          "monitor.down",
          now - 14 * MIN,
          "API gateway is down",
          "Connection timed out after 10 s",
          "critical",
          "mon_api",
        ),
        event(
          "maintenance.started",
          now - 25 * MIN,
          "Router firmware update started",
          "Edge router",
          "info",
          "mon_edge",
        ),
        event(
          "monitor.degraded",
          now - 52 * MIN,
          "Checkout flow is slow",
          "1,840 ms, limit 1,500 ms",
          "warning",
          "mon_checkout",
        ),
        event(
          "heartbeat.missed",
          now - 3 * HOUR,
          "Invoice export missed its heartbeat",
          "Expected at 12:00",
          "critical",
          "mon_invoice",
        ),
        event(
          "agent.offline",
          now - 5 * HOUR,
          "Agent syd-probe is offline",
          "Last seen from 203.0.113.41",
          "critical",
        ),
        event(
          "provider.incident",
          now - 6 * HOUR,
          "Hetzner: network disruption in FSN1",
          "Packet loss on some uplinks",
          "warning",
        ),
        event(
          "monitor.up",
          now - 26 * HOUR,
          "Outgoing mail is up again",
          "Down for 4 min",
          "info",
          "mon_smtp",
        ),
        event(
          "monitor.down",
          now - 26 * HOUR - 4 * MIN,
          "Outgoing mail is down",
          "Connection refused",
          "critical",
          "mon_smtp",
        ),
      ];

  const provider = (
    pid: string,
    name: string,
    website: string,
    subscribed: boolean,
    active = 0,
    upcoming = 0,
  ): T.Provider => ({
    id: pid,
    name,
    website,
    format: "statuspage",
    urls: [`${website}/api/v2/summary.json`],
    custom: false,
    subscribed,
    notify: subscribed,
    filters: pid === "hetzner" ? ["FSN1", "Cloud"] : [],
    last_fetched_at: now - 3 * MIN,
    last_error: null,
    active_incidents: active,
    upcoming_maintenance: upcoming,
  });
  const providers: T.Provider[] = [
    provider("aws", "Amazon Web Services", "https://health.aws.amazon.com", false),
    provider("cloudflare", "Cloudflare", "https://www.cloudflarestatus.com", true, 0, 2),
    provider("digitalocean", "DigitalOcean", "https://status.digitalocean.com", false),
    provider("github", "GitHub", "https://www.githubstatus.com", true),
    provider("gcp", "Google Cloud", "https://status.cloud.google.com", false),
    provider("hetzner", "Hetzner", "https://status.hetzner.com", true, 1),
    provider("ovhcloud", "OVHcloud", "https://network.status-ovhcloud.com", false, 0, 1),
    provider("vultr", "Vultr", "https://status.vultr.com", false),
    {
      ...provider("prv_1", "Office ISP", "https://isp.example", true),
      format: "rss",
      custom: true,
      urls: ["https://isp.example/feed.xml"],
      last_error: "The feed returned status 503",
    },
  ];
  const providerIncidents: T.ProviderIncident[] = [
    {
      id: "pin_1",
      provider_id: "hetzner",
      external_id: "h1",
      kind: "incident",
      title: "Network disruption in FSN1",
      body: "Some uplinks in Falkenstein show packet loss. Our technicians are replacing a faulty line card.",
      state: "active",
      impact: "major",
      components: ["Network"],
      regions: ["FSN1"],
      url: "https://status.hetzner.com/incident/1",
      starts_at: now - 6 * HOUR,
      ends_at: null,
      updated_at: now - 40 * MIN,
    },
    {
      id: "pin_2",
      provider_id: "cloudflare",
      external_id: "c1",
      kind: "maintenance",
      title: "Scheduled maintenance in Frankfurt (FRA)",
      body: "Traffic might be re-routed from this location.",
      state: "scheduled",
      impact: "none",
      components: ["Frankfurt"],
      regions: ["FRA"],
      url: "https://www.cloudflarestatus.com/incidents/2",
      starts_at: now + 20 * HOUR,
      ends_at: now + 25 * HOUR,
      updated_at: now - 9 * HOUR,
    },
    {
      id: "pin_3",
      provider_id: "cloudflare",
      external_id: "c2",
      kind: "maintenance",
      title: "Scheduled maintenance in Ashburn (IAD)",
      body: "",
      state: "scheduled",
      impact: "none",
      components: ["Ashburn"],
      regions: ["IAD"],
      url: null,
      starts_at: now + 3 * DAY,
      ends_at: now + 3 * DAY + 4 * HOUR,
      updated_at: now - 30 * HOUR,
    },
    {
      id: "pin_4",
      provider_id: "github",
      external_id: "g1",
      kind: "incident",
      title: "Delays in Actions runs",
      body: "Queued jobs started late. The backlog has been processed.",
      state: "resolved",
      impact: "minor",
      components: ["Actions"],
      regions: [],
      url: "https://www.githubstatus.com/incidents/3",
      starts_at: now - 2 * DAY,
      ends_at: now - 2 * DAY + 95 * MIN,
      updated_at: now - 2 * DAY + 95 * MIN,
    },
  ];

  const channels: T.NotificationChannel[] = has("empty")
    ? []
    : [
        {
          id: "chn_1",
          name: "Operations",
          kind: "slack",
          config: { webhook_url: "••••••••", channel: "#ops" },
          enabled: true,
          allow_private: false,
          created_at: now - 180 * DAY,
          last_success_at: now - 14 * MIN,
          last_error: null,
        },
        {
          id: "chn_2",
          name: "On call",
          kind: "email",
          config: { to: ["oncall@northbeam.example"] },
          enabled: true,
          allow_private: false,
          created_at: now - 180 * DAY,
          last_success_at: now - 9 * MIN,
          last_error: null,
        },
        {
          id: "chn_3",
          name: "Warehouse webhook",
          kind: "webhook",
          config: { url: "https://warehouse.example/hook", secret: "••••••••" },
          enabled: true,
          allow_private: false,
          created_at: now - 20 * DAY,
          last_success_at: now - 3 * DAY,
          last_error: "The endpoint answered with status 500",
        },
      ];
  const rule = (rid: string, name: string, config: Partial<T.RuleConfig>): T.NotificationRule => ({
    id: rid,
    name,
    enabled: true,
    created_at: now - 100 * DAY,
    config: {
      events: [
        "monitor.down",
        "monitor.up",
        "heartbeat.missed",
        "heartbeat.failed",
        "certificate.expiring",
        "agent.offline",
      ],
      scope: { kind: "everything" },
      min_severity: "info",
      steps: [{ delay_secs: 0, channel_ids: ["chn_1"] }],
      repeat_secs: 0,
      group_secs: 0,
      quiet_hours: null,
      notify_recovery: true,
      ...config,
    },
  });
  const rules = has("empty")
    ? []
    : [
        rule("rul_1", "Everything to operations", { group_secs: 60 }),
        rule("rul_2", "Tier 1 escalation", {
          scope: { kind: "tags", values: ["tier-1"] },
          min_severity: "critical",
          steps: [
            { delay_secs: 0, channel_ids: ["chn_1"] },
            { delay_secs: 600, channel_ids: ["chn_2"] },
          ],
          repeat_secs: 1800,
          quiet_hours: {
            windows: [{ days: [6, 7], start: "22:00", end: "08:00" }],
            timezone: "Europe/Berlin",
            allow_critical: true,
          },
        }),
      ];
  const deliveries: T.Delivery[] = has("empty")
    ? []
    : events.slice(0, 7).map((e, i) => ({
        id: id("dlv"),
        channel_id: ["chn_1", "chn_2", "chn_3"][i % 3],
        channel_name: ["Operations", "On call", "Warehouse webhook"][i % 3],
        rule_id: "rul_1",
        event_kind: e.kind,
        subject: e.subject,
        title: e.title,
        status: (["sent", "sent", "failed", "sent", "sent", "pending", "sent"] as const)[i],
        attempts: i === 2 ? 5 : 1,
        last_error: i === 2 ? "The endpoint answered with status 500" : null,
        created_at: e.at + 2 * SEC,
        not_before: e.at + 2 * SEC,
        sent_at: i === 2 || i === 5 ? null : e.at + 3 * SEC,
      }));

  const pageMonitors = ["mon_site", "mon_api", "mon_checkout", "mon_docs"];
  const statusPages: T.StatusPage[] = has("empty")
    ? []
    : [
        {
          id: "stp_1",
          name: "Northbeam status",
          slug: "northbeam",
          custom_domain: "status.northbeam.example",
          domain_verified: false,
          domain_token: "mly-verify-4f2c91ab70",
          access: "public",
          indexable: true,
          draft: layout(pageMonitors, "Northbeam status"),
          draft_updated_at: now - 2 * DAY,
          published_version: 7,
          published_at: now - 5 * DAY,
          has_unpublished_changes: true,
          subscriber_count: 214,
          created_at: now - 170 * DAY,
        },
        {
          id: "stp_2",
          name: "Internal systems",
          slug: "internal",
          custom_domain: null,
          domain_verified: false,
          domain_token: "mly-verify-11",
          access: "private",
          indexable: false,
          draft: layout(["mon_pg", "mon_redis"], "Internal systems"),
          draft_updated_at: now - 40 * DAY,
          published_version: null,
          published_at: null,
          has_unpublished_changes: true,
          subscriber_count: 0,
          created_at: now - 40 * DAY,
        },
      ];

  const manifest = {
    id: "monitorly.weather",
    name: "Printer supplies",
    version: "1.2.0",
    api_version: 1,
    min_monitorly: ">=0.1.0",
    description: "Reads toner and paper levels over IPP.",
    author: "Monitorly",
    homepage: "https://example.com",
    license: "Apache-2.0",
    categories: ["hardware"],
    capabilities: [
      {
        type: "monitor",
        name: "Printer",
        description: "Toner, paper and error state",
        config_schema: {
          type: "object",
          properties: {
            address: { type: "string", title: "Printer address", description: "Host name or IP address" },
            minimum: {
              type: "integer",
              title: "Lowest acceptable level",
              default: 10,
              minimum: 1,
              maximum: 100,
            },
          },
          required: ["address"],
        },
      },
      { type: "widget", id: "levels", title: "Printer supplies" },
      {
        type: "data_source",
        id: "cartridges",
        name: "Cartridges",
        config_schema: {
          type: "object",
          properties: { site: { type: "string", title: "Site", description: "Leave empty for all sites" } },
        },
      },
      {
        type: "action",
        id: "order",
        name: "Order toner",
        input_schema: {
          type: "object",
          properties: { quantity: { type: "integer", title: "Quantity", default: 1, minimum: 1 } },
        },
      },
    ],
    permissions: {
      http: ["ipp.northbeam.example"],
      storage: true,
      secrets: [],
      events: false,
      authenticate: false,
      private_network: true,
    },
    settings_schema: {
      type: "object",
      properties: {
        community: {
          type: "string",
          title: "Access key",
          format: "password",
          description: "Leave empty for printers without a key",
        },
        timeout: { type: "integer", title: "Timeout in seconds", default: 5, minimum: 1, maximum: 30 },
        colour: { type: "boolean", title: "Show colour cartridges", default: true },
      },
      required: ["timeout"],
    },
    changelog: "Reports paper jams.",
  };
  const permissions: T.PluginPermission[] = [
    {
      id: "http:ipp.northbeam.example",
      title: "Connect to ipp.northbeam.example",
      detail: "Can send and receive data over HTTP with this host.",
      sensitive: false,
    },
    {
      id: "private_network",
      title: "Reach your private network",
      detail: "HTTP requests may go to private and loopback addresses, not only the public internet.",
      sensitive: true,
    },
    {
      id: "storage",
      title: "Store data",
      detail: "Keeps a small amount of its own data in Monitorly.",
      sensitive: false,
    },
  ];
  const market = (
    mid: string,
    name: string,
    description: string,
    version: string,
    capabilities: string[],
    verified = true,
  ): T.MarketplaceEntry => ({
    id: mid,
    name,
    description,
    author: verified ? "Monitorly" : "Community",
    categories: [],
    screenshots: [],
    verified,
    downloads: Math.round(rnd() * 9000),
    versions: [
      {
        version,
        url: "https://plugins.example/x.mplug",
        sha256: "0".repeat(64),
        size: 184320,
        min_monitorly: ">=0.1.0",
        api_version: 1,
        changelog: "",
        published_at: "2026-11-20",
        permissions,
        capabilities,
      },
    ],
  });

  return {
    now,
    signedIn: !has("out") && !has("setup"),
    needsSetup: has("setup"),
    totpAsked: has("totp"),
    user,
    password: "correct-horse-81",
    org,
    members: [
      { user_id: "usr_1", email: user.email, name: user.name, role, joined_at: now - 210 * DAY },
      {
        user_id: "usr_2",
        email: "tomasz@northbeam.example",
        name: "Tomasz Wrona",
        role: "admin",
        joined_at: now - 150 * DAY,
      },
      {
        user_id: "usr_3",
        email: "ines@northbeam.example",
        name: "Inês Carvalho",
        role: "editor",
        joined_at: now - 90 * DAY,
      },
      {
        user_id: "usr_4",
        email: "board@northbeam.example",
        name: "Board readers",
        role: "viewer",
        joined_at: now - 30 * DAY,
      },
    ],
    invitations: [
      {
        id: "inv_1",
        email: "kofi@northbeam.example",
        role: "editor",
        invited_by: user.name,
        created_at: now - DAY,
        expires_at: now + 6 * DAY,
      },
    ],
    sessions: [
      {
        id: "ses_1",
        ip: "203.0.113.7",
        user_agent:
          "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36",
        created_at: now - 3 * HOUR,
        last_seen_at: now - 20 * SEC,
        expires_at: now + 29 * DAY,
        current: true,
      },
      {
        id: "ses_2",
        ip: "198.51.100.23",
        user_agent:
          "Mozilla/5.0 (iPhone; CPU iPhone OS 19_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.1 Mobile/15E148 Safari/604.1",
        created_at: now - 9 * DAY,
        last_seen_at: now - 14 * HOUR,
        expires_at: now + 21 * DAY,
        current: false,
      },
    ],
    tokens: [
      {
        id: "tok_1",
        name: "Terraform",
        prefix: "mly_7Qx2",
        scopes: ["monitors:read", "monitors:write"],
        created_by: user.name,
        created_at: now - 60 * DAY,
        expires_at: now + 120 * DAY,
        last_used_at: now - 2 * HOUR,
      },
    ],
    groups: has("empty") ? [] : groups,
    monitors,
    base,
    heartbeats: Array.from({ length: 24 }, (_, i): T.HeartbeatRecord => {
      const night = now - 7 * HOUR - Math.floor(i / 2) * DAY;
      return i % 2 === 0
        ? {
            id: id("hbt"),
            monitor_id: "mon_backup",
            phase: i === 8 ? "fail" : "success",
            at: night,
            duration_ms: 372_000 + i * 900,
            exit_code: i === 8 ? 1 : 0,
            message: i === 8 ? "pg_dump: connection refused" : "",
            metadata: null,
            ip: "10.0.4.12",
            user_agent: "curl/8.14.1",
            signed: true,
          }
        : {
            id: id("hbt"),
            monitor_id: "mon_backup",
            phase: "start",
            at: night - 372_000,
            duration_ms: null,
            exit_code: null,
            message: "",
            metadata: null,
            ip: "10.0.4.12",
            user_agent: "curl/8.14.1",
            signed: true,
          };
    }),
    heartbeatTokens: ["mon_backup", "mon_invoice", "mon_cleanup"].map((m) => ({
      id: id("hbk"),
      monitor_id: m,
      prefix: "mhb_9fK2",
      created_at: now - 90 * DAY,
      last_used_at: now - 7 * HOUR,
      expires_at: null,
    })),
    agents,
    secrets: [
      {
        id: "sec_a",
        name: "API_HEALTH_TOKEN",
        description: "Read-only token for the health endpoint",
        source: "value",
        monitor_id: null,
        version: 3,
        created_at: now - 140 * DAY,
        updated_at: now - 20 * DAY,
        last_used_at: now - 40 * SEC,
      },
      {
        id: "sec_b",
        name: "PG_MONITOR_URL",
        description: "",
        source: "env",
        monitor_id: null,
        version: 1,
        created_at: now - 90 * DAY,
        updated_at: now - 90 * DAY,
        last_used_at: null,
      },
      {
        id: "sec_c",
        name: "mon_pg.url",
        description: "Connection URL of Primary database",
        source: "value",
        monitor_id: "mon_pg",
        version: 1,
        created_at: now - 90 * DAY,
        updated_at: now - 90 * DAY,
        last_used_at: now - 30 * SEC,
      },
    ],
    secretValues: { sec_a: "example-health-token" },
    incidents,
    maintenance: has("empty")
      ? []
      : [
          {
            id: "mnt_1",
            title: "Router firmware update",
            description: "Short interruptions of up to two minutes.",
            status: "in_progress",
            starts_at: now - 25 * MIN,
            ends_at: now + 35 * MIN,
            recurrence: "none",
            timezone: "Europe/Warsaw",
            monitor_ids: ["mon_edge"],
            status_page_ids: [],
            notify_subscribers: false,
            created_at: now - 3 * DAY,
          },
          {
            id: "mnt_2",
            title: "Database upgrade to PostgreSQL 19",
            description: "The shop is read-only during the upgrade.",
            status: "scheduled",
            starts_at: now + 4 * DAY,
            ends_at: now + 4 * DAY + 2 * HOUR,
            recurrence: "none",
            timezone: "Europe/Warsaw",
            monitor_ids: ["mon_pg", "mon_checkout"],
            status_page_ids: ["stp_1"],
            notify_subscribers: true,
            created_at: now - DAY,
          },
          {
            id: "mnt_3",
            title: "Weekly backup window",
            description: "",
            status: "scheduled",
            starts_at: now + 2 * DAY,
            ends_at: now + 2 * DAY + HOUR,
            recurrence: "weekly",
            timezone: "Europe/Warsaw",
            monitor_ids: ["mon_pg"],
            status_page_ids: [],
            notify_subscribers: false,
            created_at: now - 90 * DAY,
          },
          {
            id: "mnt_4",
            title: "Kernel updates",
            description: "",
            status: "completed",
            starts_at: now - 9 * DAY,
            ends_at: now - 9 * DAY + HOUR,
            recurrence: "none",
            timezone: "Europe/Warsaw",
            monitor_ids: ["mon_host"],
            status_page_ids: [],
            notify_subscribers: false,
            created_at: now - 12 * DAY,
          },
        ],
    channels,
    rules,
    deliveries,
    statusPages,
    versions: {
      stp_1: [7, 6, 5].map((version, i) => ({
        version,
        note: ["Added the checkout", "", "New logo"][i],
        author: "Mara Lindqvist",
        created_at: now - (5 + i * 9) * DAY,
        layout: layout(pageMonitors, "Northbeam status"),
      })),
    },
    subscribers: Array.from({ length: 12 }, (_, i) => ({
      id: id("sub"),
      email: `reader${i + 1}@customer.example`,
      confirmed: i % 5 !== 0,
      created_at: now - i * 3 * DAY,
    })),
    assets: [],
    themes: [
      {
        id: "thm_1",
        name: "Lagoon",
        theme: {
          ...defaultTheme(),
          radius: 10,
          colors: { ...defaultTheme().colors, background: "#eef7f7", accent: "#0b7285" },
          colors_dark: { ...defaultTheme().colors_dark, background: "#071a1d", accent: "#66d9e8" },
        },
        created_at: now - 20 * DAY,
        updated_at: now - 20 * DAY,
      },
    ],
    providers,
    providerIncidents,
    plugins: [
      {
        id: "monitorly.weather",
        name: manifest.name,
        version: "1.2.0",
        description: manifest.description,
        author: "Monitorly",
        enabled: true,
        trust: "verified",
        manifest,
        granted: permissions.map((p) => p.id),
        settings: { timeout: 5, colour: true, community: "••••••••" },
        last_error: null,
        installed_at: now - 30 * DAY,
        updated_at: now - 8 * DAY,
      },
      {
        id: "community.matrix",
        name: "Matrix",
        version: "0.4.1",
        description: "Sends alerts to Matrix rooms.",
        author: "Community",
        enabled: false,
        trust: "unsigned",
        manifest: {
          ...manifest,
          id: "community.matrix",
          name: "Matrix",
          version: "0.4.1",
          settings_schema: null,
          capabilities: [
            {
              type: "notifier",
              name: "Matrix",
              config_schema: {
                type: "object",
                properties: { room: { type: "string", title: "Room ID" } },
                required: ["room"],
              },
            },
          ],
        },
        granted: [],
        settings: {},
        last_error: "Stopped after exceeding its memory limit",
        installed_at: now - 12 * DAY,
        updated_at: now - 12 * DAY,
      },
    ],
    marketplace: [
      market("monitorly.weather", "Printer supplies", "Reads toner and paper levels over IPP.", "1.3.0", [
        "monitor",
        "widget",
        "action",
      ]),
      market("community.matrix", "Matrix", "Sends alerts to Matrix rooms.", "0.4.1", ["notifier"], false),
      market("monitorly.ldap", "LDAP sign-in", "Lets people sign in with a directory account.", "1.0.2", [
        "auth_provider",
      ]),
      market("monitorly.snmp", "SNMP", "Queries switches, UPS units and sensors.", "2.1.0", ["monitor"]),
      market(
        "community.opsgenie",
        "Opsgenie",
        "Creates and closes Opsgenie alerts.",
        "0.9.0",
        ["notifier"],
        false,
      ),
      market(
        "monitorly.adguard",
        "AdGuard Home",
        "Shows blocked queries and latency on the overview.",
        "1.1.0",
        ["widget"],
      ),
    ],
    automations: has("empty")
      ? []
      : [
          {
            id: "aut_1",
            name: "Restart workers when the queue stalls",
            enabled: true,
            last_run_at: now - 4 * DAY,
            created_at: now - 80 * DAY,
            config: {
              trigger: { kind: "event", events: ["monitor.down"] },
              conditions: [{ field: "monitor.name", op: "contains", value: "Queue" }],
              actions: [
                {
                  kind: "http",
                  allow_private: false,
                  method: "POST",
                  url: "https://deploy.northbeam.example/restart",
                  headers: [{ name: "Authorization", value: "{{secret:API_HEALTH_TOKEN}}", sensitive: true }],
                  body: '{"service":"queue-worker"}',
                },
                {
                  kind: "notify",
                  channel_id: "chn_1",
                  title: "Workers restarted",
                  message: "{{event.title}}",
                },
              ],
              cooldown_secs: 900,
            },
          },
          {
            id: "aut_2",
            name: "Nightly deep check",
            enabled: false,
            last_run_at: null,
            created_at: now - 20 * DAY,
            config: {
              trigger: { kind: "schedule", cron: "30 3 * * *", timezone: "Europe/Berlin" },
              conditions: [],
              actions: [{ kind: "run_checks", monitor_ids: ["mon_site", "mon_api"] }],
              cooldown_secs: 0,
            },
          },
        ],
    runs: [
      {
        id: "run_1",
        automation_id: "aut_1",
        at: now - 4 * DAY,
        success: true,
        trigger: "Queue worker container is down",
        steps: [
          { kind: "http", ok: true, message: "Status 202" },
          { kind: "notify", ok: true, message: "Sent to Operations" },
        ],
      },
      {
        id: "run_2",
        automation_id: "aut_1",
        at: now - 31 * DAY,
        success: false,
        trigger: "Queue worker container is down",
        steps: [{ kind: "http", ok: false, message: "Status 503" }],
      },
    ],
    audit: [
      ["incident.status_posted", "API gateway is not responding", 6 * MIN],
      ["incident.acknowledged", "API gateway is not responding", 9 * MIN],
      ["monitor.updated", "Checkout flow", 2 * DAY],
      ["signing_secret.rotated", "API_HEALTH_TOKEN", 20 * DAY],
      ["member.invited", "kofi@northbeam.example", DAY],
    ].map(([action, target, ago]) => ({
      id: id("aud"),
      at: now - (ago as number),
      actor: user.name,
      action: action as string,
      target: target as string,
      ip: "203.0.113.7",
      details: null,
    })),
    events,
    users: [
      user,
      {
        ...user,
        id: "usr_2",
        name: "Tomasz Wrona",
        email: "tomasz@northbeam.example",
        instance_admin: false,
        totp_enabled: true,
      },
      { ...user, id: "usr_3", name: "Inês Carvalho", email: "ines@northbeam.example", instance_admin: false },
      {
        ...user,
        id: "usr_9",
        name: "Former colleague",
        email: "old@northbeam.example",
        instance_admin: false,
        disabled: true,
        last_login_at: null,
      },
    ],
    settings: {
      public_url: "https://monitor.northbeam.example",
      registration: "invite",
      require_email_verification: true,
      allow_private_targets: true,
      allowed_networks: ["10.0.0.0/8"],
      smtp: {
        host: "smtp.northbeam.example",
        port: 587,
        encryption: "starttls",
        username: "monitorly",
        password: "••••••••",
        from: "Monitorly <alerts@northbeam.example>",
      },
      marketplace_url: "https://plugins.monitorly.example/index.json",
      trusted_plugin_keys: [],
      provider_poll_secs: 300,
    },
  };
}

export const permissionsOf = (entry: T.MarketplaceEntry) => entry.versions[0].permissions;

/** Buckets with a daily rhythm, noise, a gap and failures during outages. */
export function series(
  state: State,
  mid: string | null,
  from: number,
  to: number,
  bucket: number,
): T.SeriesPoint[] {
  const base = mid ? state.base[mid] || 0 : 120;
  const monitor = state.monitors.find((m) => m.id === mid);
  const rnd = random([...(mid ?? "all")].reduce((sum, c) => sum + c.charCodeAt(0), 7));
  const points: T.SeriesPoint[] = [];
  for (let at = Math.floor(from / bucket) * bucket; at < to; at += bucket) {
    const noise = rnd();
    const hour = ((at / HOUR) % 24) / 24;
    const avg =
      base *
      (1 + 0.22 * Math.sin(hour * 2 * Math.PI - 1.4) + (noise - 0.5) * 0.18 + (noise > 0.975 ? 1.1 : 0));
    const down = monitor?.status === "down" && at + bucket > monitor.status_since;
    // A server restart: nothing was measured.
    if (at > to - (to - from) * 0.42 && at < to - (to - from) * 0.4) continue;
    points.push({
      at,
      checks: Math.max(1, Math.round(bucket / MIN)),
      failures: down ? Math.max(1, Math.round(bucket / MIN)) : 0,
      avg_ms: down || !base ? null : avg,
      min_ms: down || !base ? null : avg * 0.72,
      max_ms: down || !base ? null : avg * (1.25 + noise * 0.4),
    });
  }
  return points;
}

export function stats(state: State, mid: string | null, days: number): T.UptimeStats {
  const monitor = state.monitors.find((m) => m.id === mid);
  const rnd = random([...(mid ?? "all")].reduce((sum, c) => sum + c.charCodeAt(0), days));
  const trouble = monitor?.status === "down" ? Date.now() - monitor.status_since : 0;
  const downtime =
    monitor && monitor.last_check_at === null
      ? 0
      : trouble + (days > 1 ? Math.round(rnd() * days * 3 * MIN) : 0);
  const base = mid ? state.base[mid] || null : 131;
  return {
    from: Date.now() - days * DAY,
    to: Date.now(),
    checks: days * 1440,
    failures: Math.round(downtime / MIN),
    uptime_pct: monitor && monitor.last_check_at === null ? null : 100 - (downtime / (days * DAY)) * 100,
    downtime_ms: downtime,
    outages: downtime ? Math.max(1, Math.round(days / 14)) : 0,
    avg_ms: base,
    min_ms: base && base * 0.7,
    max_ms: base && base * 3.1,
  };
}

export function dayBars(state: State, mid: string, days: number): T.DayUptime[] {
  const rnd = random([...mid].reduce((sum, c) => sum + c.charCodeAt(0), 3));
  const monitor = state.monitors.find((m) => m.id === mid);
  return Array.from({ length: days }, (_, i) => {
    const at = Date.now() - (days - 1 - i) * DAY;
    const r = rnd();
    const last = i === days - 1 && monitor?.status === "down";
    const downtime = last
      ? Date.now() - (monitor?.status_since ?? 0)
      : r > 0.96
        ? Math.round(rnd() * 90 * MIN)
        : r > 0.93
          ? Math.round(rnd() * 8 * MIN)
          : 0;
    const unknown = i < 4 || monitor?.last_check_at === null;
    return {
      date: new Date(at).toISOString().slice(0, 10),
      uptime_pct: unknown ? null : 100 - (downtime / DAY) * 100,
      downtime_ms: unknown ? 0 : downtime,
    };
  });
}

export const hourBars = (state: State, mid: string): (number | null)[] => {
  const monitor = state.monitors.find((m) => m.id === mid);
  const rnd = random([...mid].reduce((sum, c) => sum + c.charCodeAt(0), 11));
  return Array.from({ length: 24 }, (_, i) => {
    const start = Date.now() - (24 - i) * HOUR;
    if (!monitor || monitor.status === "paused" || monitor.last_check_at === null) return null;
    if (monitor.status === "down" && start + HOUR > monitor.status_since)
      return Math.max(0, ((monitor.status_since - start) / HOUR) * 100);
    return rnd() > 0.985 ? 96 : 100;
  });
};
export { DAY, HOUR, MIN };
