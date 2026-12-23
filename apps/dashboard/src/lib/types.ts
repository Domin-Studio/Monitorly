// Mirrors crates/core/src and docs/api-contract.md. Timestamps are Unix milliseconds.

import type { Theme } from "../editor/model/types";

export type Millis = number;
/** Shown by the API in place of a stored secret; sending it back keeps the stored value. */
export const MASK = "••••••••";

export interface Page<T> {
  data: T[];
  next_cursor: string | null;
}

export type MonitorStatus = "pending" | "up" | "degraded" | "down" | "maintenance" | "paused";
export type CheckStatus = "up" | "degraded" | "down";
export type Quorum = "any" | "majority" | "all";
export type IncidentStatus = "investigating" | "identified" | "monitoring" | "resolved";
export type IncidentSeverity = "minor" | "major" | "critical";
export type MaintenanceStatus = "scheduled" | "in_progress" | "completed" | "cancelled";
export type HeartbeatPhase = "start" | "success" | "fail";
export type Role = "viewer" | "editor" | "admin" | "owner";
export type Severity = "info" | "warning" | "critical";
export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type JsonObject = Record<string, any>;

export interface User {
  id: string;
  email: string;
  name: string;
  email_verified: boolean;
  totp_enabled: boolean;
  instance_admin: boolean;
  disabled: boolean;
  timezone: string;
  created_at: Millis;
  last_login_at: Millis | null;
}

export interface OrgSettings {
  raw_retention_days: number;
  hourly_retention_days: number;
  daily_retention_days: number;
  auto_incidents: boolean;
  auto_incident_delay_secs: number;
  auto_resolve_incidents: boolean;
  auto_incident_severity: IncidentSeverity;
  overview_layout: unknown;
  /** Empty for the built-in colours, `preset:<name>` or the ID of a theme. */
  dashboard_theme: string;
}

export interface SavedTheme {
  id: string;
  name: string;
  theme: Theme;
  created_at: Millis;
  updated_at: Millis;
}

export interface Organisation {
  id: string;
  name: string;
  slug: string;
  created_at: Millis;
  role: Role | null;
  settings: OrgSettings;
}

export interface Member {
  user_id: string;
  email: string;
  name: string;
  role: Role;
  joined_at: Millis;
}

export interface Invitation {
  id: string;
  email: string;
  role: Role;
  invited_by: string;
  created_at: Millis;
  expires_at: Millis;
}

export interface Session {
  id: string;
  ip: string;
  user_agent: string;
  created_at: Millis;
  last_seen_at: Millis;
  expires_at: Millis;
  current: boolean;
}

export interface ApiToken {
  id: string;
  name: string;
  prefix: string;
  scopes: string[];
  created_by: string;
  created_at: Millis;
  expires_at: Millis | null;
  last_used_at: Millis | null;
}

export interface MonitorGroup {
  id: string;
  name: string;
  description: string;
  position: number;
  created_at: Millis;
}

export interface Header {
  name: string;
  value: string;
  sensitive: boolean;
}
export type HttpAuth =
  | { kind: "none" }
  | { kind: "basic"; username: string; password: string }
  | { kind: "bearer"; token: string }
  | { kind: "api_key"; header: string; value: string };
export type AssertionSource = "body" | "json" | "header" | "status" | "latency_ms";
export type AssertionOp =
  | "equals"
  | "not_equals"
  | "contains"
  | "not_contains"
  | "matches"
  | "exists"
  | "not_exists"
  | "greater_than"
  | "less_than";
export interface Assertion {
  source: AssertionSource;
  path: string;
  op: AssertionOp;
  value: string;
}
export interface HttpCheck {
  url: string;
  method: string;
  headers: Header[];
  body: string | null;
  auth: HttpAuth;
  expected_status: string[];
  assertions: Assertion[];
  follow_redirects: boolean;
  max_redirects: number;
  expect_final_url: string | null;
  verify_tls: boolean;
  cert_warn_days: number | null;
}
export interface TcpCheck {
  host: string;
  port: number;
  send: string | null;
  expect: string | null;
}
export interface UdpCheck {
  host: string;
  port: number;
  payload: string;
  hex: boolean;
  expect: string | null;
}
export interface PingCheck {
  host: string;
  count: number;
  max_loss_pct: number;
}
export interface DnsCheck {
  name: string;
  record: string;
  resolver: string | null;
  expected: string[];
  exact: boolean;
}
export interface TlsCheck {
  host: string;
  port: number;
  server_name: string | null;
  warn_days: number;
  critical_days: number;
  verify_chain: boolean;
}
export interface DomainCheck {
  domain: string;
  warn_days: number;
  critical_days: number;
  expected_nameservers: string[];
}
export interface WebsocketCheck {
  url: string;
  headers: Header[];
  send: string | null;
  expect: string | null;
  verify_tls: boolean;
}
export interface DatabaseCheck {
  engine: "postgres" | "mysql" | "redis" | "mongodb";
  url: string;
  query: string | null;
}
export interface GameCheck {
  protocol: "source" | "minecraft_java" | "minecraft_bedrock" | "fivem";
  host: string;
  port: number;
  min_players: number | null;
}
export interface DockerCheck {
  container: string;
  require_healthy: boolean;
}
export interface SystemCheck {
  max_cpu_pct: number | null;
  max_memory_pct: number | null;
  max_disk_pct: number | null;
  disk: string | null;
  max_load1: number | null;
  max_network_mbps: number | null;
}
export interface ProcessCheck {
  name: string;
  min_count: number;
}
export interface ScriptCheck {
  name: string;
}
export interface ExtractRule {
  var: string;
  source: AssertionSource;
  path: string;
}
export interface HttpStep {
  name: string;
  request: HttpCheck;
  extract: ExtractRule[];
}
export interface StepsCheck {
  steps: HttpStep[];
}
export interface HeartbeatSpec {
  interval_secs: number;
  grace_secs: number;
  cron: string | null;
  timezone: string | null;
  max_runtime_secs: number | null;
  require_signature: boolean;
}
export interface PluginCheck {
  plugin_id: string;
  config: JsonObject;
}

export type CheckSpec =
  | ({ type: "http" } & HttpCheck)
  | ({ type: "tcp" } & TcpCheck)
  | ({ type: "udp" } & UdpCheck)
  | ({ type: "ping" } & PingCheck)
  | ({ type: "dns" } & DnsCheck)
  | ({ type: "tls" } & TlsCheck)
  | ({ type: "domain" } & DomainCheck)
  | ({ type: "websocket" } & WebsocketCheck)
  | ({ type: "database" } & DatabaseCheck)
  | ({ type: "game" } & GameCheck)
  | ({ type: "docker" } & DockerCheck)
  | ({ type: "system" } & SystemCheck)
  | ({ type: "process" } & ProcessCheck)
  | ({ type: "script" } & ScriptCheck)
  | ({ type: "steps" } & StepsCheck)
  | ({ type: "heartbeat" } & HeartbeatSpec)
  | ({ type: "plugin" } & PluginCheck);
export type CheckKind = CheckSpec["type"];
export type SpecOf<K extends CheckKind> = Extract<CheckSpec, { type: K }>;

export type FailureKind =
  | "timeout"
  | "dns"
  | "connect"
  | "tls"
  | "protocol"
  | "status"
  | "assertion"
  | "threshold"
  | "expiry"
  | "missed"
  | "job_failed"
  | "blocked"
  | "internal";

export interface CheckOutcome {
  status: CheckStatus;
  latency_ms: number | null;
  message: string;
  failure: FailureKind | null;
  details?: JsonObject;
}

export interface ScheduleWindow {
  /** 1 = Monday to 7 = Sunday. */
  days: number[];
  start: string;
  end: string;
}
export interface ProviderLink {
  provider_id: string;
  components: string[];
}
export interface MonitorSettings {
  interval_secs: number;
  timeout_ms: number;
  retries: number;
  retry_interval_secs: number;
  failure_threshold: number;
  recovery_threshold: number;
  locations: string[];
  quorum: Quorum;
  latency_warn_ms: number | null;
  allow_private: boolean;
  depends_on: string[];
  schedule: ScheduleWindow[];
  schedule_timezone: string;
  provider_links: ProviderLink[];
  auto_incidents: boolean | null;
}

export interface Monitor {
  id: string;
  org_id: string;
  name: string;
  description: string;
  group_id: string | null;
  tags: string[];
  spec: CheckSpec;
  settings: MonitorSettings;
  enabled: boolean;
  status: MonitorStatus;
  status_since: Millis;
  last_check_at: Millis | null;
  last_latency_ms: number | null;
  last_message: string;
  last_details: JsonObject | null;
  created_at: Millis;
  updated_at: Millis;
}
export interface MonitorInput {
  name: string;
  description: string;
  group_id: string | null;
  tags: string[];
  spec: CheckSpec;
  settings: MonitorSettings;
  enabled: boolean;
}
export interface MonitorCreated {
  monitor: Monitor;
  heartbeat_token?: string;
  signing_secret?: string;
}

export interface LocationState {
  location: string;
  location_name: string;
  status: MonitorStatus;
  consecutive_failures: number;
  consecutive_successes: number;
  last_check_at: Millis | null;
  last_latency_ms: number | null;
  last_message: string;
}
export interface CheckResult {
  monitor_id: string;
  location: string;
  at: Millis;
  status: CheckStatus;
  latency_ms: number | null;
  message: string;
  failure: FailureKind | null;
  details: JsonObject | null;
}
export interface SeriesPoint {
  at: Millis;
  checks: number;
  failures: number;
  avg_ms: number | null;
  min_ms: number | null;
  max_ms: number | null;
}
export interface Series {
  bucket_ms: number;
  points: SeriesPoint[];
}
export interface UptimeStats {
  from: Millis;
  to: Millis;
  checks: number;
  failures: number;
  uptime_pct: number | null;
  downtime_ms: number;
  outages: number;
  avg_ms: number | null;
  min_ms: number | null;
  max_ms: number | null;
}
export type UptimeByDays = Record<"1" | "7" | "30" | "90", UptimeStats>;
export interface DayUptime {
  date: string;
  uptime_pct: number | null;
  downtime_ms: number;
}
export interface StatusPeriod {
  monitor_id: string;
  status: MonitorStatus;
  started_at: Millis;
  ended_at: Millis | null;
  reason: string;
  provider_incident_id: string | null;
}
export interface HeartbeatRecord {
  id: string;
  monitor_id: string;
  phase: HeartbeatPhase;
  at: Millis;
  duration_ms: number | null;
  exit_code: number | null;
  message: string;
  metadata: Json;
  ip: string;
  user_agent: string;
  signed: boolean;
}
export interface HeartbeatToken {
  id: string;
  monitor_id: string;
  prefix: string;
  created_at: Millis;
  last_used_at: Millis | null;
  expires_at: Millis | null;
}

export interface DiskMetrics {
  mount: string;
  used: number;
  total: number;
}
export interface HostMetrics {
  at: Millis;
  cpu_pct: number;
  memory_used: number;
  memory_total: number;
  swap_used: number;
  swap_total: number;
  load1: number;
  net_rx_bps: number;
  net_tx_bps: number;
  uptime_secs: number;
  disks: DiskMetrics[];
}
export interface Agent {
  id: string;
  name: string;
  location: string;
  enabled: boolean;
  online: boolean;
  version: string;
  hostname: string;
  os: string;
  arch: string;
  allowed_kinds: string[];
  scripts: string[];
  last_ip: string;
  last_seen_at: Millis | null;
  last_metrics: HostMetrics | null;
  created_at: Millis;
}

export interface Secret {
  id: string;
  name: string;
  description: string;
  source: "value" | "env";
  monitor_id: string | null;
  version: number;
  created_at: Millis;
  updated_at: Millis;
  last_used_at: Millis | null;
}

export interface IncidentUpdate {
  id: string;
  status: IncidentStatus;
  message: string;
  public: boolean;
  author: string;
  at: Millis;
}
export interface Incident {
  id: string;
  title: string;
  status: IncidentStatus;
  severity: IncidentSeverity;
  origin: "manual" | "automatic" | "automation";
  cause: string;
  monitor_ids: string[];
  status_page_ids: string[];
  started_at: Millis;
  acknowledged_at: Millis | null;
  acknowledged_by: string | null;
  resolved_at: Millis | null;
  updates: IncidentUpdate[];
  created_at: Millis;
}
export interface Maintenance {
  id: string;
  title: string;
  description: string;
  status: MaintenanceStatus;
  starts_at: Millis;
  ends_at: Millis;
  recurrence: "none" | "daily" | "weekly" | "monthly";
  timezone: string;
  monitor_ids: string[];
  status_page_ids: string[];
  notify_subscribers: boolean;
  created_at: Millis;
}

export interface ChannelField {
  name: string;
  label: string;
  type: "text" | "password" | "textarea" | "number" | "select" | "bool" | "list";
  required: boolean;
  sensitive: boolean;
  help: string;
  options?: string[];
  default?: Json;
}
export interface ChannelKind {
  kind: string;
  name: string;
  description?: string;
  fields: ChannelField[];
}
export interface NotificationChannel {
  id: string;
  name: string;
  kind: string;
  config: JsonObject;
  enabled: boolean;
  /** Set by administrators; lets the channel reach private addresses. */
  allow_private: boolean;
  created_at: Millis;
  last_success_at: Millis | null;
  last_error: string | null;
}
export type RuleScope =
  | { kind: "everything" }
  | { kind: "monitors"; values: string[] }
  | { kind: "groups"; values: string[] }
  | { kind: "tags"; values: string[] };
export interface RuleStep {
  delay_secs: number;
  channel_ids: string[];
}
export interface QuietHours {
  windows: ScheduleWindow[];
  timezone: string;
  allow_critical: boolean;
}
export interface RuleConfig {
  events: EventKind[];
  scope: RuleScope;
  min_severity: Severity;
  steps: RuleStep[];
  repeat_secs: number;
  group_secs: number;
  quiet_hours: QuietHours | null;
  notify_recovery: boolean;
}
export interface NotificationRule {
  id: string;
  name: string;
  enabled: boolean;
  config: RuleConfig;
  created_at: Millis;
}
export interface Delivery {
  id: string;
  channel_id: string;
  channel_name: string;
  rule_id: string | null;
  event_kind: string;
  subject: string;
  title: string;
  status: "pending" | "sent" | "failed" | "cancelled";
  attempts: number;
  last_error: string | null;
  created_at: Millis;
  not_before: Millis;
  sent_at: Millis | null;
}

export interface StatusPage {
  id: string;
  name: string;
  slug: string;
  custom_domain: string | null;
  domain_verified: boolean;
  domain_token: string;
  access: "public" | "password" | "private";
  indexable: boolean;
  /** Layout document; see crates/status-pages/src/schema.rs. */
  draft: JsonObject;
  draft_updated_at: Millis;
  published_version: number | null;
  published_at: Millis | null;
  has_unpublished_changes: boolean;
  subscriber_count: number;
  created_at: Millis;
}
export interface StatusPageVersion {
  version: number;
  note: string;
  author: string;
  created_at: Millis;
  layout?: JsonObject;
}
export interface Subscriber {
  id: string;
  email: string;
  confirmed: boolean;
  created_at: Millis;
}
export interface Asset {
  id: string;
  name: string;
  content_type: string;
  size: number;
  url: string;
  created_at: Millis;
}

export type ProviderFormat =
  "statuspage" | "rss" | "atom" | "aws" | "gcp" | "vultr" | "json" | "webhook" | "plugin";
export interface Provider {
  id: string;
  name: string;
  website: string;
  format: ProviderFormat;
  urls: string[];
  custom: boolean;
  subscribed: boolean;
  notify: boolean;
  filters: string[];
  last_fetched_at: Millis | null;
  last_error: string | null;
  active_incidents: number;
  upcoming_maintenance: number;
}
/** Dotted paths into a custom JSON feed; an empty path tries common names. See crates/providers/src/mapping.rs. */
export interface JsonMapping {
  items: string;
  id: string;
  title: string;
  body: string;
  state: string;
  kind: string;
  impact: string;
  start: string;
  end: string;
  updated: string;
  components: string;
  regions: string;
  url: string;
  state_values: Record<string, string>;
  kind_values: Record<string, string>;
  impact_values: Record<string, string>;
}
export interface ProviderIncident {
  id: string;
  provider_id: string;
  external_id: string;
  kind: "incident" | "maintenance";
  title: string;
  body: string;
  state: "scheduled" | "active" | "resolved";
  impact: "none" | "minor" | "major" | "critical";
  components: string[];
  regions: string[];
  url: string | null;
  starts_at: Millis;
  ends_at: Millis | null;
  updated_at: Millis;
}

export interface Plugin {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  enabled: boolean;
  trust: "verified" | "signed" | "unsigned";
  manifest: JsonObject;
  granted: string[];
  settings: JsonObject | null;
  last_error: string | null;
  installed_at: Millis;
  updated_at: Millis;
}
export interface PluginLog {
  at: Millis;
  level: string;
  message: string;
}
export interface PluginPermission {
  id: string;
  title: string;
  detail: string;
  sensitive: boolean;
}
export interface PluginInspection {
  upload_id: string;
  manifest: JsonObject;
  trust: Plugin["trust"];
  permissions: PluginPermission[];
  compatible: boolean;
  problems: string[];
}
export interface MarketplaceVersion {
  version: string;
  url: string;
  sha256: string;
  size?: number;
  min_monitorly: string;
  api_version: number;
  changelog: string;
  published_at: string;
  permissions: PluginPermission[];
  capabilities: string[];
}
export interface MarketplaceEntry {
  id: string;
  name: string;
  description: string;
  author: string;
  homepage?: string;
  license?: string;
  categories: string[];
  icon?: string;
  screenshots: string[];
  verified: boolean;
  downloads?: number;
  versions: MarketplaceVersion[];
}
export interface PluginMonitorKind {
  plugin_id: string;
  name: string;
  description: string;
  config_schema: JsonSchema;
}
export interface PluginWidget {
  plugin_id: string;
  widget: string;
  title: string;
  output: View | null;
  /** Why the plugin could not render, e.g. a permission it lacks. */
  error?: string | null;
}
export type Tone = "neutral" | "up" | "degraded" | "down" | "maintenance";
/** Declarative plugin output; see crates/plugins/src/ui.rs. */
export type ViewNode =
  | { type: "stat"; label: string; value: string; unit?: string | null; tone?: Tone; detail?: string | null }
  | { type: "text"; text: string; tone?: Tone; url?: string | null }
  | { type: "table"; columns: string[]; rows: { text: string; tone?: Tone; url?: string | null }[][] }
  | { type: "list"; items: { text: string; detail?: string | null; tone?: Tone; url?: string | null }[] }
  | { type: "progress"; label: string; value: number; tone?: Tone; detail?: string | null }
  | { type: "sparkline"; label: string; points: (number | null)[]; unit?: string | null; tone?: Tone }
  | { type: "badge"; text: string; tone?: Tone }
  | { type: "group"; title?: string | null; direction?: "column" | "row"; children: ViewNode[] };
export interface View {
  nodes: ViewNode[];
}
/** The subset of JSON Schema that plugin forms use. */
export interface JsonSchema {
  type?: string | string[];
  title?: string;
  description?: string;
  default?: Json;
  enum?: (string | number)[];
  enumNames?: string[];
  format?: string;
  properties?: Record<string, JsonSchema>;
  required?: string[];
  items?: JsonSchema;
  minimum?: number;
  maximum?: number;
  minLength?: number;
  maxLength?: number;
  pattern?: string;
  /** Marks credentials; also recognised as `format: "password"`. */
  sensitive?: boolean;
  [key: string]: unknown;
}

export type AutomationTrigger =
  | { kind: "event"; events: EventKind[] }
  | { kind: "schedule"; cron: string; timezone: string }
  | { kind: "webhook" };
export interface AutomationCondition {
  field: string;
  op: AssertionOp;
  value: string;
}
export type AutomationAction =
  | { kind: "http"; method: string; url: string; headers: Header[]; body: string; allow_private: boolean }
  | { kind: "notify"; channel_id: string; title: string; message: string }
  | { kind: "create_incident"; title: string; message: string; severity: IncidentSeverity }
  | { kind: "resolve_incident"; message: string }
  | { kind: "pause_monitors"; monitor_ids: string[] }
  | { kind: "resume_monitors"; monitor_ids: string[] }
  | { kind: "run_checks"; monitor_ids: string[] }
  | { kind: "start_maintenance"; monitor_ids: string[]; title: string; duration_secs: number }
  | { kind: "plugin"; plugin_id: string; action: string; input: Json };
export interface AutomationConfig {
  trigger: AutomationTrigger;
  conditions: AutomationCondition[];
  actions: AutomationAction[];
  cooldown_secs: number;
}
export interface Automation {
  id: string;
  name: string;
  enabled: boolean;
  config: AutomationConfig;
  last_run_at: Millis | null;
  created_at: Millis;
}
export interface AutomationRun {
  id: string;
  automation_id: string;
  at: Millis;
  success: boolean;
  trigger: string;
  steps: { kind: string; ok: boolean; message: string }[];
}

export interface AuditEntry {
  id: string;
  at: Millis;
  actor: string;
  action: string;
  target: string;
  ip: string;
  details: Json;
}

export const EVENT_KINDS = [
  "monitor.down",
  "monitor.up",
  "monitor.degraded",
  "certificate.expiring",
  "domain.expiring",
  "heartbeat.missed",
  "heartbeat.failed",
  "agent.offline",
  "agent.online",
  "incident.created",
  "incident.updated",
  "incident.resolved",
  "maintenance.scheduled",
  "maintenance.started",
  "maintenance.completed",
  "provider.incident",
  "provider.maintenance",
  "provider.resolved",
  "test",
] as const;
export type EventKind = (typeof EVENT_KINDS)[number];

export interface MonitorlyEvent {
  id: string;
  kind: EventKind;
  org_id: string;
  at: Millis;
  severity: Severity;
  title: string;
  message: string;
  monitor: {
    id: string;
    name: string;
    kind: string;
    target: string;
    group_id: string | null;
    tags: string[];
  } | null;
  incident_id: string | null;
  subject: string;
  url: string | null;
  data: Json;
}
export type LiveMessage =
  | {
      type: "monitor_result";
      monitor_id: string;
      location: string;
      at: Millis;
      status: MonitorStatus;
      check: CheckStatus;
      latency_ms: number | null;
      message: string;
    }
  | { type: "event"; event: MonitorlyEvent }
  | { type: "agent_metrics"; agent_id: string; metrics: HostMetrics }
  | { type: "changed"; collection: string; id: string | null };

export interface OverviewMonitor {
  id: string;
  name: string;
  status: MonitorStatus;
  latency_ms: number | null;
  bars: (number | null)[];
}
export interface Overview {
  counts: Record<"total" | MonitorStatus, number>;
  uptime_24h: number | null;
  uptime_30d: number | null;
  active_incidents: Incident[];
  events: MonitorlyEvent[];
  response: SeriesPoint[];
  agents: Agent[];
  announcements: ProviderIncident[];
  monitors: OverviewMonitor[];
}
export interface Analytics {
  total: UptimeStats;
  previous: UptimeStats;
  mttr_ms: number | null;
  series: SeriesPoint[];
  monitors: { monitor_id: string; name: string; stats: UptimeStats; provider_downtime_ms: number }[];
  locations: { location: string; name: string; stats: UptimeStats }[];
  incidents_by_day: { date: string; count: number }[];
  failures_by_kind: { kind: FailureKind; count: number }[];
}

export interface Smtp {
  host: string;
  port: number;
  encryption: "tls" | "starttls" | "none";
  username: string;
  password: string;
  from: string;
}
export type Registration = "closed" | "invite" | "open";
export interface SetupState {
  needed: boolean;
  database_configured: boolean;
  defaults: { public_url: string; database_url: string };
}
export interface AuthConfig {
  registration: Registration;
  email_enabled: boolean;
  auth_plugins: { id: string; name: string }[];
  version: string;
}
export interface InstanceSettings {
  public_url: string;
  registration: Registration;
  require_email_verification: boolean;
  allow_private_targets: boolean;
  allowed_networks: string[];
  smtp: Smtp | null;
  marketplace_url: string;
  trusted_plugin_keys: string[];
  provider_poll_secs: number;
}
export interface SystemInfo {
  version: string;
  uptime_secs: number;
  database: { type: string; version: string; size_bytes: number | null; ok: boolean };
  scheduler: { monitors: number; running: number; queued: number; lag_ms: number };
  writer_queue: number;
  deliveries_pending: number;
  agents_online: number;
  memory_bytes: number;
}
export interface TestOutcome {
  ok: boolean;
  message: string;
}
