// Reports the start and the result of a job to a heartbeat monitor.
//
// Node.js 18 or newer, no packages. Variables: MONITORLY_URL, MONITORLY_MONITOR,
// MONITORLY_HEARTBEAT_TOKEN and, for signed reports, MONITORLY_HEARTBEAT_SECRET.

import { createHmac } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

/** Sends one report. Monitoring must not break the job, so problems are only printed. */
export async function report(event, details = {}) {
  const { MONITORLY_URL, MONITORLY_MONITOR, MONITORLY_HEARTBEAT_TOKEN, MONITORLY_HEARTBEAT_SECRET } = process.env;
  const url = `${MONITORLY_URL?.replace(/\/+$/, "")}/api/v1/heartbeat/${MONITORLY_MONITOR}/${event}`;
  const body = JSON.stringify(details);
  const headers = {
    authorization: `Bearer ${MONITORLY_HEARTBEAT_TOKEN}`,
    "content-type": "application/json",
  };
  if (MONITORLY_HEARTBEAT_SECRET) {
    const timestamp = String(Date.now());
    const signature = createHmac("sha256", MONITORLY_HEARTBEAT_SECRET).update(`${timestamp}.${body}`).digest("hex");
    headers["x-monitorly-timestamp"] = timestamp;
    headers["x-monitorly-signature"] = `v1=${signature}`;
  }
  for (let attempt = 1; ; attempt++) {
    try {
      const response = await fetch(url, { method: "POST", headers, body, signal: AbortSignal.timeout(10_000) });
      if (!response.ok) throw new Error(`${response.status} ${await response.text()}`);
      return;
    } catch (error) {
      if (attempt === 3) {
        console.error(`The ${event} report was not delivered: ${error.message}`);
        return;
      }
      await sleep(1000 * attempt);
    }
  }
}

/** Runs a job. What it returns becomes `message` and `metadata` of the report. */
export async function withHeartbeat(job) {
  await report("start");
  let details;
  try {
    details = await job();
  } catch (error) {
    await report("fail", { message: String(error) });
    throw error;
  }
  await report("success", details);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  await withHeartbeat(async () => {
    // The job.
    let total = 0;
    for (let i = 0; i < 1_000_000; i++) total += i;
    return { message: "Calculated a sum", metadata: { total } };
  });
}
