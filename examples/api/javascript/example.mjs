// Creates a monitor, reads its result, opens an incident, and removes both again.
//
// Node.js 18 or newer, no packages. Variables: MONITORLY_URL and MONITORLY_TOKEN.

import { setTimeout as sleep } from "node:timers/promises";

const { MONITORLY_URL, MONITORLY_TOKEN } = process.env;
if (!MONITORLY_URL || !MONITORLY_TOKEN) {
  console.error("Set MONITORLY_URL and MONITORLY_TOKEN");
  process.exit(2);
}
const base = `${MONITORLY_URL.replace(/\/+$/, "")}/api/v1`;

class ApiError extends Error {
  constructor(status, error) {
    super(`${status} ${error.code}: ${error.message}`);
    this.status = status;
    this.code = error.code;
    this.fields = error.fields ?? {};
  }
}

async function call(method, path, body) {
  for (let attempt = 0; ; attempt++) {
    const response = await fetch(base + path, {
      method,
      headers: {
        authorization: `Bearer ${MONITORLY_TOKEN}`,
        ...(body && { "content-type": "application/json" }),
      },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(30_000),
    });
    const text = await response.text();
    if (response.ok) return text ? JSON.parse(text) : null;
    if (response.status === 429 && attempt < 2) {
      await sleep(1000 * Number(response.headers.get("retry-after") ?? 1));
      continue;
    }
    let error;
    try {
      ({ error } = JSON.parse(text));
    } catch {
      // Not from the API, for example from a proxy.
    }
    throw new ApiError(response.status, error ?? { code: "unknown", message: text.slice(0, 200) });
  }
}

/** All entries of a list, page by page. */
async function* every(path) {
  let cursor;
  do {
    const query = new URLSearchParams({ limit: "200", ...(cursor && { cursor }) });
    const page = await call("GET", `${path}?${query}`);
    yield* page.data;
    cursor = page.next_cursor;
  } while (cursor);
}

// A token belongs to one organisation.
const { organisations } = await call("GET", "/me");
const org = `/orgs/${organisations[0].id}`;

const { monitor } = await call("POST", `${org}/monitors`, {
  name: "API example",
  spec: { type: "http", url: "https://example.com" },
  settings: { interval_secs: 300 },
});
console.log("Created", monitor.id);
try {
  // The first check runs at once.
  let state = monitor;
  for (let i = 0; i < 30 && state.last_check_at === null; i++) {
    await sleep(1000);
    state = await call("GET", `${org}/monitors/${monitor.id}`);
  }
  console.log("Status:", state.status);

  const { 1: day } = await call("GET", `${org}/monitors/${monitor.id}/uptime`);
  console.log("Uptime in the last 24 hours:", day.uptime_pct, "%");
  console.log("Average response time:", day.avg_ms, "ms");

  const incident = await call("POST", `${org}/incidents`, {
    title: "API example",
    message: "Opened by a program.",
    severity: "minor",
    monitor_ids: [monitor.id],
  });
  console.log("Opened", incident.id);
  await call("POST", `${org}/incidents/${incident.id}/updates`, { status: "resolved", message: "All good." });
  await call("DELETE", `${org}/incidents/${incident.id}`);
} finally {
  await call("DELETE", `${org}/monitors/${monitor.id}`);
}
console.log("Removed the monitor and the incident");

let others = 0;
for await (const _ of every(`${org}/monitors`)) others++;
console.log(others, "other monitors");
