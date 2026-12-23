import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { createRawSnippet, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import Dialog from "./Dialog.svelte";
import Menu from "./Menu.svelte";
import PickList from "./PickList.svelte";
import TagInput from "./TagInput.svelte";
import Tabs from "./Tabs.svelte";
import FieldHarness from "./Field.test.svelte";

afterEach(cleanup);
const text = (html: string) => createRawSnippet(() => ({ render: () => html }));

describe("Field", () => {
  it("connects label, help and error with the control", async () => {
    const { rerender } = render(FieldHarness, { label: "Address", help: "Where to look.", optional: true });
    const input = screen.getByRole("textbox", { name: "Address optional" });
    expect(input.getAttribute("aria-invalid")).not.toBe("true");
    await rerender({ label: "Address", help: "Where to look.", error: "Enter a URL." });
    expect(input.getAttribute("aria-invalid")).toBe("true");
    const described = input.getAttribute("aria-describedby")?.split(" ") ?? [];
    expect(described.map((id) => document.getElementById(id)?.textContent?.trim())).toEqual([
      "Enter a URL.",
      "Where to look.",
    ]);
  });
  it("returns numbers, and null for an empty number", async () => {
    const seen: unknown[] = [];
    render(FieldHarness, { label: "Port", type: "number", onvalue: (v: unknown) => seen.push(v) });
    const input = screen.getByRole("spinbutton");
    await fireEvent.input(input, { target: { value: "443" } });
    await fireEvent.input(input, { target: { value: "" } });
    expect(seen.slice(-2)).toEqual([443, null]);
  });
});

describe("Dialog", () => {
  it("submits with Enter and closes", async () => {
    const onsubmit = vi.fn();
    const onclose = vi.fn();
    render(Dialog, { open: true, title: "Rename", onsubmit, onclose, children: text("<p>Body</p>") });
    const dialog = screen.getByRole("dialog", { name: "Rename" });
    await fireEvent.submit(dialog.querySelector("form") as HTMLFormElement);
    expect(onsubmit).toHaveBeenCalledOnce();
    await fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(onclose).toHaveBeenCalledOnce();
  });
  it("ignores Escape while it holds something that is shown once", async () => {
    const onclose = vi.fn();
    render(Dialog, { open: true, title: "Token", persistent: true, onclose, children: text("<p>x</p>") });
    const event = new Event("cancel", { cancelable: true });
    await fireEvent(screen.getByRole("dialog"), event);
    expect(event.defaultPrevented).toBe(true);
    expect(onclose).not.toHaveBeenCalled();
  });
});

describe("Menu", () => {
  it("moves with arrow keys and letters and skips disabled entries", async () => {
    const remove = vi.fn();
    render(Menu, {
      label: "Actions",
      items: [
        { label: "Edit" },
        { label: "Pause", disabled: true },
        "separator" as const,
        { label: "Delete", onselect: remove },
      ],
    });
    const panel = screen.getByRole("menu", { hidden: true });
    // jsdom hides popovers for good, and hidden elements cannot take focus.
    panel.removeAttribute("popover");
    await fireEvent(panel, Object.assign(new Event("toggle"), { newState: "open" }));
    await tick();
    const items = screen.getAllByRole("menuitem", { hidden: true });
    await vi.waitFor(() => expect(document.activeElement).toBe(items[0]));
    await fireEvent.keyDown(items[0], { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[2]);
    await fireEvent.keyDown(items[2], { key: "e" });
    expect(document.activeElement).toBe(items[0]);
    await fireEvent.click(items[2]);
    expect(remove).toHaveBeenCalledOnce();
  });
});

describe("PickList", () => {
  const items = Array.from({ length: 8 }, (_, i) => ({ id: `m${i}`, label: i < 3 ? `Web ${i}` : `DB ${i}` }));
  it("selects only what the search shows", async () => {
    render(PickList, { items, label: "Monitors" });
    await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "web" } });
    expect(screen.getAllByRole("checkbox")).toHaveLength(3);
    await fireEvent.click(screen.getByRole("button", { name: "Select matches" }));
    screen.getByText("3 of 8 selected");
    await fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    screen.getByText("0 of 8 selected");
  });
});

describe("TagInput", () => {
  it("adds on Enter and comma, without duplicates, and removes with Backspace", async () => {
    render(TagInput, { values: ["a"], label: "Tags" });
    const input = screen.getByRole("textbox", { name: "Tags" });
    await fireEvent.input(input, { target: { value: "b, a, c" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    const names = () => screen.queryAllByRole("button").map((b) => b.getAttribute("aria-label"));
    expect(names()).toEqual(["Remove a", "Remove b", "Remove c"]);
    await fireEvent.keyDown(input, { key: "Backspace" });
    expect(names()).toEqual(["Remove a", "Remove b"]);
  });
});

describe("Tabs", () => {
  it("wraps around with the arrow keys", async () => {
    const onchange = vi.fn();
    render(Tabs, {
      label: "Views",
      value: "one",
      items: [
        { id: "one", label: "One" },
        { id: "two", label: "Two" },
      ],
      onchange,
    });
    await fireEvent.keyDown(screen.getByRole("tab", { name: "One" }), { key: "ArrowLeft" });
    expect(onchange).toHaveBeenCalledWith("two");
    expect(document.activeElement).toBe(screen.getByRole("tab", { name: "Two" }));
  });
});
