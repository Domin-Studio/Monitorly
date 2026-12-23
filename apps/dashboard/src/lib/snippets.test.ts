import { expect, it } from "vitest";
import { heartbeatSnippets } from "./snippets";

const input = {
  origin: "https://monitor.example",
  monitorId: "mon_1",
  token: "mhb_token",
  secret: "sign_me",
  signed: false,
  cron: "0 2 * * *",
};

it("puts address and token into every language", () => {
  const list = heartbeatSnippets(input);
  expect(list).toHaveLength(9);
  // The Docker and Task Scheduler examples only start one of the other scripts.
  const direct = list.filter((s) => !s.code.includes("with-heartbeat."));
  expect(direct.length).toBeGreaterThanOrEqual(6);
  for (const s of direct) {
    expect(s.code, s.name).toContain("https://monitor.example/heartbeat/mon_1");
    expect(s.code, s.name).toContain("mhb_token");
    expect(s.code, s.name).not.toContain("sign_me");
  }
});

it("signs only when asked to", () => {
  const signed = heartbeatSnippets({ ...input, signed: true }).filter((s) => s.code.includes("sign_me"));
  expect(signed.length).toBeGreaterThan(5);
  for (const s of signed) expect(s.code, s.name).toMatch(/X-Monitorly-Signature/i);
});
