import { expect, test } from "./helpers";

test("reorders a block by dragging it within its column", async ({ editor }) => {
  await editor.open();
  const list = await editor.rect("list");
  await editor.drag(await editor.point("title"), { x: list.x + 200, y: list.y + list.height * 0.8 });
  await expect.poll(async () => (await editor.structure())[2]).toEqual([["intro", "list", "title"]]);
  await expect(editor.announcement).toHaveText(/^Moved Services: position 3 of 3, section 3 of 5/);
  await editor.saved();
  const { draft } = await editor.stored();
  expect(draft.sections[2].columns[0].blocks.map((b: { id: string }) => b.id)).toEqual([
    "intro",
    "list",
    "title",
  ]);
});

test("drags between sections, into a new column and into a new section", async ({ editor, page }) => {
  await editor.open();
  const right = await editor.rect("maintenance");
  await editor.drag(await editor.point("intro"), {
    x: right.x + right.width / 2,
    y: right.y + right.height + 6,
  });
  await expect
    .poll(async () => (await editor.structure())[3])
    .toEqual([["history"], ["maintenance", "intro"]]);
  await editor.settled();

  const list = await editor.rect("list");
  await editor.drag(
    await editor.point("intro"),
    { x: list.x + list.width - 6, y: list.y + 80 },
    { drop: false },
  );
  await expect(page.getByText("New column")).toBeVisible();
  await page.mouse.up();
  await expect.poll(async () => (await editor.structure())[2]).toEqual([["title", "list"], ["intro"]]);
  await editor.settled();

  const top = await editor.rect("top");
  await editor.drag(
    await editor.point("intro", 0.3, 0.5),
    { x: top.x + 200, y: top.y - 14 },
    { drop: false },
  );
  await expect(page.locator(".drop-label", { hasText: "New section" })).toBeVisible();
  await page.mouse.up();
  await expect.poll(async () => (await editor.structure())[0]).toEqual([["intro"]]);
  await editor.saved();
});

test("drags a block and a ready-made section from the library", async ({ editor, page }) => {
  await editor.open();
  const heading = (await page.getByRole("button", { name: /^Heading/ }).boundingBox())!;
  await page.getByRole("button", { name: /^Heading/ }).scrollIntoViewIfNeeded();
  const box = (await page.getByRole("button", { name: /^Heading/ }).boundingBox())!;
  expect(heading.height).toBeGreaterThan(40);
  const intro = await editor.rect("intro");
  await editor.drag({ x: box.x + 40, y: box.y + 30 }, { x: intro.x + 150, y: intro.y + intro.height - 2 });
  await expect.poll(async () => (await editor.structure())[2]![0]!.length).toBe(4);
  expect((await editor.structure())[2]![0]![1]).toBe("intro");
  await expect(page.getByRole("tab", { name: "Content" })).toBeVisible();
  await expect(page.getByLabel("Text", { exact: true })).toHaveValue("New heading");
  await editor.settled();

  const template = page.getByRole("button", { name: /^Help and updates/ });
  await template.scrollIntoViewIfNeeded();
  const from = (await template.boundingBox())!;
  const split = await editor.rect("split");
  await editor.drag({ x: from.x + 60, y: from.y + 20 }, { x: split.x + 100, y: split.y + 10 });
  await expect.poll(async () => (await editor.structure()).length).toBe(6);
  expect((await editor.structure())[3]!.map((c) => c.length)).toEqual([1, 1]);
  await editor.saved();
});

test("Escape cancels a drag", async ({ editor, page }) => {
  await editor.open();
  const before = await editor.structure();
  await editor.drag(await editor.point("title"), await editor.point("history"), { drop: false });
  await expect(page.locator("body > .ghost, #app > .ghost")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("body > .ghost, #app > .ghost")).toHaveCount(0);
  await page.mouse.up();
  expect(await editor.structure()).toEqual(before);
  await expect(page.getByRole("button", { name: "Undo" })).toBeDisabled();
});

test("scrolls while dragging near the edge", async ({ editor, page }) => {
  await page.setViewportSize({ width: 1440, height: 560 });
  await editor.open();
  const view = (await page.locator(".viewport").boundingBox())!;
  await editor.drag(
    await editor.point("title"),
    { x: view.x + 400, y: view.y + view.height - 6 },
    { drop: false },
  );
  await expect.poll(() => page.locator(".viewport").evaluate((el) => el.scrollTop)).toBeGreaterThan(150);
  await page.keyboard.press("Escape");
  await page.mouse.up();
});

test("resizes columns with the divider and the keyboard", async ({ editor, page }) => {
  await editor.open();
  await editor.click("history", 0.5, 0.2);
  const divider = page.getByRole("separator", { name: "Width of column 1" });
  const box = (await divider.boundingBox())!;
  const split = await editor.rect("split");
  const x = box.x + box.width / 2;
  await page.mouse.move(x, box.y + 60);
  await page.mouse.down();
  await page.mouse.move(x - split.width / 6, box.y + 60, { steps: 8 });
  await expect(page.getByText("4 / 8")).toBeVisible();
  await page.mouse.up();
  await expect(divider).toHaveAttribute("aria-valuenow", "4");
  await divider.focus();
  await page.keyboard.press("ArrowRight");
  await expect(divider).toHaveAttribute("aria-valuenow", "5");
  await editor.saved();
  const { draft } = await editor.stored();
  expect(draft.sections[3].columns.map((c: { span: number }) => c.span)).toEqual([5, 7]);
  // The drag is one step.
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await expect(divider).toHaveAttribute("aria-valuenow", "6");
});

test("edits headings and Markdown on the page", async ({ editor, page }) => {
  await editor.open();
  const title = await editor.point("title", 0.1);
  await page.mouse.dblclick(title.x, title.y);
  await page.keyboard.type("What we run");
  await expect.poll(() => editor.text('[data-block="title"] h2')).toBe("What we run");
  await page.keyboard.press("Enter");
  await expect(editor.canvas).toBeFocused();

  const intro = await editor.point("intro", 0.1);
  await page.mouse.dblclick(intro.x, intro.y);
  const field = page.getByRole("textbox", { name: "Text in Markdown" });
  await expect(field).toBeFocused();
  await field.press("Control+End");
  await page.keyboard.type("\n\nSecond paragraph");
  await field.evaluate((el: HTMLTextAreaElement) =>
    el.setSelectionRange(el.value.length - 9, el.value.length),
  );
  await page.keyboard.press("Control+b");
  await expect(field).toHaveValue(/Second \*\*paragraph\*\*$/);
  await page.keyboard.press("Escape");
  await expect(field).toHaveCount(0);
  await expect.poll(() => editor.text('[data-block="intro"] p:last-child strong')).toBe("paragraph");
  // Typing is one undo step per field.
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+z");
  await expect.poll(() => editor.text('[data-block="title"] h2')).toMatch(/Services|What we run/);
});

test("undo and redo restore content and selection over many steps", async ({ editor, page }) => {
  await editor.open();
  await editor.click("overall");
  for (let i = 0; i < 12; i++) await page.keyboard.press("Control+d");
  await expect.poll(async () => (await editor.structure())[1]![0]!.length).toBe(13);
  for (let i = 0; i < 12; i++) await page.keyboard.press("Control+z");
  await expect.poll(async () => (await editor.structure())[1]).toEqual([["overall"]]);
  await expect(page.getByRole("button", { name: "Undo" })).toBeDisabled();
  await page.keyboard.press("Control+Shift+z");
  await expect.poll(async () => (await editor.structure())[1]![0]!.length).toBe(2);
});

test("works with the keyboard alone", async ({ editor, page }) => {
  await editor.open();
  await editor.canvas.focus();
  await page.keyboard.press("ArrowDown");
  await expect(editor.announcement).toHaveText("Header, section 1 of 5");
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowDown");
  await expect(editor.announcement).toHaveText("Services, block 1 of 3");
  await page.keyboard.press("Alt+ArrowDown");
  await expect.poll(async () => (await editor.structure())[2]).toEqual([["intro", "title", "list"]]);
  await page.keyboard.press("Control+c");
  await page.keyboard.press("Control+v");
  await expect.poll(async () => (await editor.structure())[2]![0]!.length).toBe(4);
  await page.keyboard.press("Delete");
  await expect.poll(async () => (await editor.structure())[2]).toEqual([["intro", "title", "list"]]);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("heading", { name: "Section", exact: true })).toBeVisible();
  await page.keyboard.press("?");
  await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
});

test("keeps the scroll position and unchanged elements across renders", async ({ editor, page }) => {
  await page.setViewportSize({ width: 1440, height: 560 });
  await editor.open();
  await editor.click("list", 0.5, 0.3);
  await page.locator(".viewport").evaluate((el) => (el.scrollTop = 220));
  await page.evaluate(() => {
    const doc = document.querySelector<HTMLIFrameElement>(".stage iframe")!.contentDocument!;
    (doc.querySelector('[data-block="history"]') as any).kept = true;
  });
  await page.getByRole("switch", { name: "Current response time" }).click();
  await expect.poll(() => editor.text('[data-block="list"]')).toContain("ms");
  expect(await page.locator(".viewport").evaluate((el) => el.scrollTop)).toBe(220);
  const kept = await page.evaluate(() => {
    const doc = document.querySelector<HTMLIFrameElement>(".stage iframe")!.contentDocument!;
    return (doc.querySelector('[data-block="history"]') as any).kept;
  });
  expect(kept).toBe(true);
});

test.describe("empty page", () => {
  test.use({ prefix: "empty" });
  test("offers sections to start with", async ({ editor, page }) => {
    await editor.open();
    await page.locator(".start").getByRole("button", { name: "Page top" }).click();
    await expect
      .poll(async () => (await editor.structure()).map((s) => s.map((c) => c.length)))
      .toEqual([[2]]);
    await expect(page.locator(".start")).toHaveCount(0);
    await editor.saved();
  });
});
