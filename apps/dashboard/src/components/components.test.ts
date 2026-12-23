import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import LineChart from "../charts/LineChart.svelte";
import { latency, setTimezone } from "../lib/format";
import type { JsonSchema } from "../lib/types";
import SchemaHarness from "./SchemaForm.test.svelte";
import PluginView from "./PluginView.svelte";
import SecretInput from "./SecretInput.svelte";

beforeAll(() => setTimezone("UTC"));
afterEach(cleanup);

describe("SchemaForm", () => {
  const schema: JsonSchema = {
    type: "object",
    required: ["host"],
    properties: {
      host: { type: "string", title: "Host" },
      port: { type: "integer", default: 631 },
      key: { type: "string", format: "password", title: "Access key" },
      mode: { type: "string", enum: ["a", "b"], title: "Mode" },
      limits: { type: "array", items: { type: "number" }, title: "Limits" },
      targets: {
        type: "array",
        title: "Targets",
        items: { type: "object", required: ["url"], properties: { url: { type: "string", title: "URL" } } },
      },
    },
  };
  const setup = (errors = {}) => {
    let value: Record<string, unknown> = {};
    render(SchemaHarness, { schema, errors, onvalue: (v: Record<string, unknown>) => (value = v) });
    return () => value;
  };
  it("applies defaults, types and removal of empty values", async () => {
    const value = setup();
    expect(value()).toEqual({ port: 631 });
    await fireEvent.input(screen.getByLabelText("Host"), { target: { value: "printer" } });
    await fireEvent.input(screen.getByLabelText(/^Port/), { target: { value: "80" } });
    const limits = screen.getByLabelText(/^Limits/);
    await fireEvent.input(limits, { target: { value: "1.5, x, 2" } });
    await fireEvent.keyDown(limits, { key: "Enter" });
    expect(value()).toEqual({ host: "printer", port: 80, limits: [1.5, 2] });
    await fireEvent.input(screen.getByLabelText("Host"), { target: { value: "" } });
    expect(value()).not.toHaveProperty("host");
  });
  it("hides passwords and shows errors of nested entries at their field", async () => {
    setup({ "targets[0].url": "Is not a URL" });
    expect(screen.getByLabelText(/^Access key/).getAttribute("type")).toBe("password");
    await fireEvent.click(screen.getByRole("button", { name: "Add entry" }));
    screen.getByText("Is not a URL");
    expect(screen.getByLabelText("URL").getAttribute("aria-invalid")).toBe("true");
  });
});

describe("SecretInput", () => {
  it("never shows a stored credential and can keep it", async () => {
    render(SecretInput, { value: "{{secret:monitor.mon_1.password}}", sensitive: true, label: "Password" });
    screen.getByText("Stored securely");
    expect(document.body.innerHTML).not.toContain("mon_1");
    await fireEvent.click(screen.getByRole("button", { name: "Replace" }));
    expect(screen.getByLabelText("Password").getAttribute("type")).toBe("password");
    await fireEvent.click(screen.getByRole("button", { name: "Keep the stored value" }));
    screen.getByText("Stored securely");
  });
  it("keeps references to the vault readable", () => {
    render(SecretInput, { value: "{{secret:API_TOKEN}}", sensitive: true, label: "Token" });
    expect(screen.getByLabelText("Token").getAttribute("type")).toBe("text");
  });
});

describe("PluginView", () => {
  it("links only to web addresses and treats text as text", () => {
    const { container } = render(PluginView, {
      view: {
        nodes: [
          { type: "text", text: "<img src=x onerror=alert(1)>", url: "javascript:alert(1)" },
          { type: "text", text: "Manual", url: "https://docs.example" },
        ],
      },
    });
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual(["https://docs.example"]);
  });
});

describe("LineChart", () => {
  const points = [
    { at: 0, value: 100 },
    { at: 60_000, value: null },
    { at: 120_000, value: 250 },
  ];
  const props = { label: "Response time", from: 0, to: 120_000, bucketMs: 60_000, format: latency };
  it("reads values with the keyboard", async () => {
    render(LineChart, { ...props, series: [{ name: "Average", points }] });
    const plot = screen.getByRole("slider", { name: "Response time" });
    await fireEvent.keyDown(plot, { key: "End" });
    expect(plot.getAttribute("aria-valuetext")).toContain("Average 250 ms");
    await fireEvent.keyDown(plot, { key: "ArrowLeft" });
    expect(plot.getAttribute("aria-valuetext")).toContain("Average no data");
    await fireEvent.keyDown(plot, { key: "Escape" });
    expect(plot.getAttribute("aria-valuetext")).toContain("arrow keys");
  });
  it("offers the same values as a table", async () => {
    render(LineChart, { ...props, series: [{ name: "Average", points }] });
    await fireEvent.click(screen.getByRole("button", { name: "Show as table" }));
    const rows = screen.getAllByRole("row").map((r) => r.textContent?.replace(/\s+/g, " ").trim());
    expect(rows).toHaveLength(4);
    expect(rows[1]).toContain("250 ms");
    expect(rows[2]).toContain("–");
  });
  it("says so when there is nothing to draw", () => {
    render(LineChart, { ...props, series: [{ name: "Average", points: [] }] });
    screen.getByText("No measurements in this period.");
    expect(screen.queryByRole("button")).toBeNull();
  });
});
