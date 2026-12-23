import { afterEach, describe, expect, it, vi } from "vitest";
import { all, api, ApiError, fieldErrors, setUnauthenticatedHandler, withQuery } from "./api";

const answer = (status: number, body?: unknown, headers: Record<string, string> = {}) =>
  new Response(body === undefined ? null : JSON.stringify(body), { status, headers });
function stub(...responses: (Response | Error)[]) {
  const fetch = vi.fn<(url: string, init: RequestInit) => Promise<Response>>(async () => {
    const next = responses.shift();
    if (!next || next instanceof Error) throw next ?? new Error("unexpected request");
    return next;
  });
  vi.stubGlobal("fetch", fetch);
  return fetch;
}
afterEach(() => {
  vi.unstubAllGlobals();
  setUnauthenticatedHandler(() => {});
});

it("leaves empty values out of the query", () => {
  expect(withQuery("/x", { a: "", b: null, c: 0, d: false, e: "é&" })).toBe("/x?c=0&d=false&e=%C3%A9%26");
});

describe("requests", () => {
  it("sends the CSRF header with changes only", async () => {
    const fetch = stub(answer(200, {}), answer(204));
    await api.get("/a");
    expect(await api.post("/b", { x: 1 })).toBeUndefined();
    const headers = fetch.mock.calls.map(([, init]) => init.headers as Record<string, string>);
    expect(headers[0]["X-Monitorly-Csrf"]).toBeUndefined();
    expect(headers[1]["X-Monitorly-Csrf"]).toBe("1");
    expect(fetch.mock.calls[1][1].body).toBe('{"x":1}');
  });
  it("turns server errors into field messages", async () => {
    stub(
      answer(422, { error: { code: "validation", message: "Check it", fields: { url: "is not a URL" } } }),
    );
    const error = await api.post("/b", {}).catch((e) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 422, code: "validation", message: "Check it" });
    expect(fieldErrors(error)).toEqual({ url: "Is not a URL" });
    expect(fieldErrors(new Error("other"))).toEqual({});
  });
  it("explains limits and an unreachable server", async () => {
    stub(answer(429, undefined, { "retry-after": "30" }), new TypeError("failed"));
    await expect(api.get("/a")).rejects.toThrow("Try again in 30 seconds");
    await expect(api.get("/a")).rejects.toMatchObject({ code: "network" });
  });
  it("reports an ended session unless the caller expects it", async () => {
    const ended = vi.fn();
    setUnauthenticatedHandler(ended);
    stub(answer(401), answer(401));
    await api.get("/a", undefined, { allow401: true }).catch(() => {});
    expect(ended).not.toHaveBeenCalled();
    await api.get("/a").catch(() => {});
    expect(ended).toHaveBeenCalledOnce();
  });
  it("follows cursors", async () => {
    const fetch = stub(
      answer(200, { data: [1, 2], next_cursor: "c2" }),
      answer(200, { data: [3], next_cursor: null }),
    );
    expect(await all("/list", { tag: "a" })).toEqual([1, 2, 3]);
    expect(fetch.mock.calls[1][0]).toBe("/api/v1/list?limit=200&tag=a&cursor=c2");
  });
});
