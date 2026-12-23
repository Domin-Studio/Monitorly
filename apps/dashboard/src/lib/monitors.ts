import type {
  CheckKind,
  CheckSpec,
  FailureKind,
  HttpCheck,
  Monitor,
  MonitorSettings,
  MonitorStatus,
  SpecOf,
} from "./types";

export interface KindInfo {
  kind: CheckKind;
  name: string;
  text: string;
  group: "Web and API" | "Network" | "Services" | "Jobs" | "On a host, through an agent";
}

export const KINDS: readonly KindInfo[] = [
  {
    kind: "http",
    name: "HTTP",
    text: "Status code, content, JSON values and response time of a URL",
    group: "Web and API",
  },
  {
    kind: "steps",
    name: "Multi-step HTTP",
    text: "A sequence of requests that pass values on, such as a sign-in",
    group: "Web and API",
  },
  {
    kind: "websocket",
    name: "WebSocket",
    text: "Connects, optionally sends a message and checks the reply",
    group: "Web and API",
  },
  {
    kind: "tls",
    name: "TLS certificate",
    text: "Validity, chain and days until expiry",
    group: "Web and API",
  },
  {
    kind: "domain",
    name: "Domain expiry",
    text: "Registration end date and nameservers",
    group: "Web and API",
  },
  {
    kind: "ping",
    name: "Ping",
    text: "ICMP reachability, packet loss and round-trip time",
    group: "Network",
  },
  {
    kind: "tcp",
    name: "TCP port",
    text: "A port accepts connections, optionally with an expected reply",
    group: "Network",
  },
  { kind: "udp", name: "UDP", text: "Sends a payload and waits for an answer", group: "Network" },
  { kind: "dns", name: "DNS", text: "A record resolves to the expected values", group: "Network" },
  {
    kind: "database",
    name: "Database",
    text: "PostgreSQL, MySQL, Redis or MongoDB answers",
    group: "Services",
  },
  {
    kind: "game",
    name: "Game server",
    text: "Source, Minecraft and FiveM servers with player counts",
    group: "Services",
  },
  {
    kind: "heartbeat",
    name: "Heartbeat",
    text: "A cron job, backup or script reports in on time",
    group: "Jobs",
  },
  {
    kind: "docker",
    name: "Docker container",
    text: "A container is running and healthy",
    group: "On a host, through an agent",
  },
  {
    kind: "system",
    name: "Host resources",
    text: "CPU, memory, disk, load and network limits",
    group: "On a host, through an agent",
  },
  {
    kind: "process",
    name: "Process or service",
    text: "A process is running often enough",
    group: "On a host, through an agent",
  },
  {
    kind: "script",
    name: "Script",
    text: "A script the agent operator has allowed locally",
    group: "On a host, through an agent",
  },
];

const names = Object.fromEntries(KINDS.map((k) => [k.kind, k.name]));
export const kindName = (kind: string) => names[kind] ?? (kind === "plugin" ? "Plugin" : kind);
export const isAgentOnly = (kind: CheckKind) => ["docker", "system", "process", "script"].includes(kind);

export const defaultHttp = (url = ""): HttpCheck => ({
  url,
  method: "GET",
  headers: [],
  body: null,
  auth: { kind: "none" },
  expected_status: ["200-299"],
  assertions: [],
  follow_redirects: true,
  max_redirects: 5,
  expect_final_url: null,
  verify_tls: true,
  cert_warn_days: 14,
});

export function defaultSpec<K extends CheckKind>(kind: K): SpecOf<K> {
  const specs: { [P in CheckKind]: () => SpecOf<P> } = {
    http: () => ({ type: "http", ...defaultHttp() }),
    tcp: () => ({ type: "tcp", host: "", port: 443, send: null, expect: null }),
    udp: () => ({ type: "udp", host: "", port: 53, payload: "", hex: false, expect: null }),
    ping: () => ({ type: "ping", host: "", count: 3, max_loss_pct: 50 }),
    dns: () => ({ type: "dns", name: "", record: "A", resolver: null, expected: [], exact: false }),
    tls: () => ({
      type: "tls",
      host: "",
      port: 443,
      server_name: null,
      warn_days: 14,
      critical_days: 3,
      verify_chain: true,
    }),
    domain: () => ({ type: "domain", domain: "", warn_days: 30, critical_days: 3, expected_nameservers: [] }),
    websocket: () => ({
      type: "websocket",
      url: "",
      headers: [],
      send: null,
      expect: null,
      verify_tls: true,
    }),
    database: () => ({ type: "database", engine: "postgres", url: "", query: null }),
    game: () => ({ type: "game", protocol: "source", host: "", port: 27015, min_players: null }),
    docker: () => ({ type: "docker", container: "", require_healthy: true }),
    system: () => ({
      type: "system",
      max_cpu_pct: 90,
      max_memory_pct: 90,
      max_disk_pct: 85,
      disk: null,
      max_load1: null,
      max_network_mbps: null,
    }),
    process: () => ({ type: "process", name: "", min_count: 1 }),
    script: () => ({ type: "script", name: "" }),
    steps: () => ({ type: "steps", steps: [{ name: "Step 1", request: defaultHttp(), extract: [] }] }),
    heartbeat: () => ({
      type: "heartbeat",
      interval_secs: 86400,
      grace_secs: 900,
      cron: null,
      timezone: null,
      max_runtime_secs: null,
      require_signature: false,
    }),
    plugin: () => ({ type: "plugin", plugin_id: "", config: {} }),
  };
  return specs[kind]() as SpecOf<K>;
}

export const defaultSettings = (): MonitorSettings => ({
  interval_secs: 60,
  timeout_ms: 10_000,
  retries: 1,
  retry_interval_secs: 5,
  failure_threshold: 1,
  recovery_threshold: 1,
  locations: ["server"],
  quorum: "majority",
  latency_warn_ms: null,
  allow_private: false,
  depends_on: [],
  schedule: [],
  schedule_timezone: "UTC",
  provider_links: [],
  auto_incidents: null,
});

export function stripUserinfo(raw: string): string {
  try {
    const url = new URL(raw);
    url.username = "";
    url.password = "";
    return url.toString();
  } catch {
    return raw;
  }
}

/** Same wording as `CheckSpec::target` in the core crate, made a little friendlier where it helps. */
export function target(spec: CheckSpec): string {
  switch (spec.type) {
    case "http":
    case "websocket":
      return stripUserinfo(spec.url)
        .replace(/^(https|wss):\/\//, "")
        .replace(/\/$/, "");
    case "tcp":
    case "udp":
    case "game":
      return `${spec.host}:${spec.port}`;
    case "tls":
      return spec.port === 443 ? spec.host : `${spec.host}:${spec.port}`;
    case "ping":
      return spec.host;
    case "dns":
      return `${spec.record} ${spec.name}`;
    case "domain":
      return spec.domain;
    case "database":
      return { postgres: "PostgreSQL", mysql: "MySQL", redis: "Redis", mongodb: "MongoDB" }[spec.engine];
    case "docker":
      return spec.container;
    case "system":
      return "CPU, memory and disk";
    case "process":
    case "script":
      return spec.name;
    case "steps":
      return `${spec.steps.length} ${spec.steps.length === 1 ? "step" : "steps"}`;
    case "heartbeat":
      return spec.cron ? `cron ${spec.cron}` : "";
    case "plugin":
      return spec.plugin_id;
  }
}

/** Host whose operator might publish a status page. */
export function hostOf(spec: CheckSpec): string {
  if ("host" in spec) return spec.host;
  const url = spec.type === "steps" ? spec.steps[0]?.request.url : "url" in spec ? spec.url : "";
  if (spec.type === "domain") return spec.domain;
  if (spec.type === "dns") return spec.name;
  if (spec.type === "database") return "";
  try {
    return new URL(url).hostname;
  } catch {
    return "";
  }
}

/** Suggests a readable name from the target until the user types one. */
export function suggestName(spec: CheckSpec): string {
  if (
    spec.type === "steps" ||
    spec.type === "system" ||
    spec.type === "heartbeat" ||
    spec.type === "database"
  )
    return "";
  return (spec.type === "http" || spec.type === "websocket" ? hostOf(spec) : target(spec)).replace(
    /^www\./,
    "",
  );
}

export const failureNames: Record<FailureKind, string> = {
  timeout: "Timeout",
  dns: "DNS lookup",
  connect: "Connection",
  tls: "TLS",
  protocol: "Protocol",
  status: "Status code",
  assertion: "Assertion",
  threshold: "Threshold",
  expiry: "Expiry",
  missed: "Missed heartbeat",
  job_failed: "Job failed",
  blocked: "Blocked by policy",
  internal: "Checker error",
};

const ORDER: MonitorStatus[] = ["down", "degraded", "maintenance", "pending", "up", "paused"];
export const statusRank = (status: MonitorStatus) => ORDER.indexOf(status);

/** Problems first, then by name. */
export const byUrgency = (a: Pick<Monitor, "status" | "name">, b: Pick<Monitor, "status" | "name">) =>
  statusRank(a.status) - statusRank(b.status) || a.name.localeCompare(b.name);

/** Every problem in a spec that can be found without asking the server. */
export function validateSpec(spec: CheckSpec): Record<string, string> {
  const errors: Record<string, string> = {};
  const url = (value: string, schemes: string[], key: string) => {
    if (!value.trim()) errors[key] = "Enter a URL.";
    else if (!value.includes("{{")) {
      try {
        if (!schemes.includes(new URL(value).protocol)) throw new Error();
      } catch {
        errors[key] = `Enter a full URL that starts with ${schemes.map((s) => `${s}//`).join(" or ")}.`;
      }
    }
  };
  if ("host" in spec && !spec.host.trim()) errors.host = "Enter a host name or IP address.";
  if ("port" in spec && !(spec.port >= 1 && spec.port <= 65535))
    errors.port = "Use a port between 1 and 65535.";
  switch (spec.type) {
    case "http":
      url(spec.url, ["https:", "http:"], "url");
      break;
    case "websocket":
      url(spec.url, ["wss:", "ws:"], "url");
      break;
    case "steps":
      spec.steps.forEach((step, i) => url(step.request.url, ["https:", "http:"], `steps.${i}.url`));
      break;
    case "dns":
      if (!spec.name.trim()) errors.name = "Enter the name to look up.";
      break;
    case "domain":
      if (!spec.domain.trim()) errors.domain = "Enter a domain, for example example.com.";
      break;
    case "database":
      if (!spec.url.trim()) errors.url = "Enter a connection URL.";
      break;
    case "docker":
      if (!spec.container.trim()) errors.container = "Enter a container name or ID.";
      break;
    case "process":
      if (!spec.name.trim()) errors.name = "Enter a process name.";
      break;
    case "script":
      if (!spec.name.trim()) errors.name = "Choose a script.";
      break;
    case "heartbeat":
      if (spec.cron === null && spec.interval_secs < 10) errors.interval_secs = "Use at least 10 seconds.";
      if (spec.cron !== null && spec.cron.trim().split(/\s+/).length !== 5)
        errors.cron = "Use five fields: minute, hour, day of month, month and weekday.";
      break;
    case "plugin":
      break;
  }
  return errors;
}
