import { expect, test } from "./helpers";

test("previews devices at real widths and both colour schemes", async ({ editor, page }) => {
  await editor.open();
  const inner = () =>
    page.locator(".stage iframe").evaluate((el: HTMLIFrameElement) => ({
      width: el.contentWindow!.innerWidth,
      background: getComputedStyle(el.contentDocument!.body).backgroundColor,
    }));
  expect((await inner()).width).toBe(1080);
  await page.getByRole("radio", { name: "Mobile" }).check({ force: true });
  expect((await inner()).width).toBe(390);
  const history = await editor.rect("history");
  await expect.poll(async () => (await editor.rect("maintenance")).y).toBeGreaterThan(history.y + 50);
  await page.getByRole("button", { name: /Showing light mode/ }).click();
  await expect.poll(async () => (await inner()).background).toBe("rgb(15, 20, 22)");

  await page.getByRole("button", { name: "Preview", exact: true }).click();
  const preview = page.frameLocator('iframe[title="Page as visitors see it"]').owner();
  await expect(preview).toBeVisible();
  expect(await preview.evaluate((el: HTMLIFrameElement) => el.contentWindow!.innerWidth)).toBeLessThanOrEqual(
    390,
  );
  await page.keyboard.press("Escape");
  await expect(preview).toHaveCount(0);
});

test("publishes with a summary and note, then restores the old version", async ({ editor, page }) => {
  await editor.open();
  await editor.click("overall");
  await page.keyboard.press("Delete");
  await editor.click("title", 0.1);
  await page.getByLabel("Text", { exact: true }).fill("Our services");
  await page.getByRole("button", { name: "Publish" }).click();
  const dialog = page.getByRole("dialog", { name: "Publish changes" });
  await expect(dialog.getByText("Removed “Overall status”")).toBeVisible();
  await expect(dialog.getByText("Edited “Our services”")).toBeVisible();
  await dialog.getByLabel("Note").fill("Shorter page");
  await dialog.getByRole("button", { name: "Publish" }).click();
  await expect(page.getByText("Version 2 is live")).toBeVisible();
  expect((await editor.stored()).published_version).toBe(2);

  await page.getByRole("button", { name: "Versions" }).click();
  await expect(page.getByRole("button", { name: /Version 2.*Shorter page/s })).toBeVisible();
  await page.getByRole("button", { name: /Version 1/ }).click();
  await expect(page.getByText("Read only. Your draft is unchanged.")).toBeVisible();
  await expect.poll(() => editor.text('[data-block="title"] h2')).toBe("Services");
  await page.getByRole("button", { name: "Restore to draft" }).click();
  await expect(page.getByText("Version 1 is now the draft")).toBeVisible();
  await expect.poll(() => editor.text('[data-block="overall"]')).toContain("degraded");
  // Restoring can be undone like any other change.
  await page.getByRole("button", { name: "Undo (Ctrl+Z)" }).click();
  await expect.poll(() => editor.text('[data-block="title"] h2')).toBe("Our services");
  await editor.saved();
});

test.describe("new page", () => {
  test.use({ prefix: "new" });
  test("explains the first publication", async ({ editor, page }) => {
    await editor.open();
    await page.getByRole("button", { name: "Publish" }).click();
    const dialog = page.getByRole("dialog", { name: "Publish page" });
    await expect(dialog.getByText("has not been published before")).toBeVisible();
    await dialog.getByRole("button", { name: "Publish" }).click();
    await expect(page.getByText("Version 1 is live")).toBeVisible();
  });
});

test("offers a choice when someone else saved meanwhile", async ({ editor, page }) => {
  await editor.open();
  const other = async (text: string) => {
    const { draft, draft_updated_at } = await editor.stored();
    draft.sections[2].columns[0].blocks[0].props.text = text;
    const response = await page.request.put(`/api/v1/orgs/org_1/status-pages/${editor.id}/draft`, {
      headers: { "X-Monitorly-Csrf": "1" },
      data: { layout: draft, base_updated_at: draft_updated_at },
    });
    expect(response.ok()).toBe(true);
  };
  await other("Theirs");
  await editor.click("overall");
  await page.keyboard.press("Control+d");
  await page.keyboard.press("Control+s");
  await expect(page.getByText("Someone else saved this page")).toBeVisible();
  await page.getByRole("button", { name: "Replace with mine" }).click();
  await expect(page.getByText("Draft saved")).toBeVisible();
  expect((await editor.stored()).draft.sections[1].columns[0].blocks).toHaveLength(2);

  await other("Theirs again");
  await page.keyboard.press("Control+z");
  await page.keyboard.press("Control+s");
  await page.getByRole("button", { name: "Load their version" }).click();
  await expect.poll(() => editor.text('[data-block="title"] h2')).toBe("Theirs again");
  await expect(page.getByText("Draft saved")).toBeVisible();
});

test("keeps edits while offline and saves them when the connection returns", async ({
  editor,
  page,
  context,
}) => {
  await editor.open();
  await context.setOffline(true);
  await editor.click("overall");
  await page.keyboard.press("Control+d");
  await page.keyboard.press("Control+s");
  await expect(page.getByText("Not saved, retrying")).toBeVisible();
  // Structure changes do not wait for the server.
  expect((await editor.structure())[1]![0]).toHaveLength(2);
  await context.setOffline(false);
  await expect(page.getByText("Draft saved")).toBeVisible();
  expect((await editor.stored()).draft.sections[1].columns[0].blocks).toHaveLength(2);
});

test("reorders and renames in the layers list", async ({ editor, page }) => {
  await editor.open();
  await page.keyboard.press("2");
  const tree = page.getByRole("tree", { name: "Page structure" });
  await tree.getByRole("treeitem", { name: "Services", exact: true }).first().focus();
  await page.keyboard.press("F2");
  await page.getByRole("textbox", { name: "Section name" }).fill("What we run");
  await page.keyboard.press("Enter");
  const row = tree.getByRole("treeitem", { name: "What we run" });
  await expect(row).toBeFocused();
  await page.keyboard.press("Alt+ArrowUp");
  await expect.poll(async () => (await editor.structure())[1]).toEqual([["title", "intro", "list"]]);
  await expect(row).toBeFocused();

  const from = (await tree.getByRole("treeitem", { name: "Monitor list" }).boundingBox())!;
  const to = (await tree.getByRole("treeitem", { name: "Past incidents" }).boundingBox())!;
  await editor.drag({ x: from.x + 60, y: from.y + 12 }, { x: to.x + 60, y: to.y + 4 });
  await expect
    .poll(async () => (await editor.structure())[3])
    .toEqual([["list", "history"], ["maintenance"]]);
  await editor.saved();
});

test("chooses, orders and names monitors", async ({ editor, page }) => {
  await editor.open();
  await editor.click("list", 0.5, 0.3);
  await page.getByRole("button", { name: "Choose monitors" }).click();
  await page.getByRole("searchbox", { name: "Search Monitors" }).fill("cdn");
  await page.getByRole("checkbox", { name: "Image CDN" }).check();
  await page.keyboard.press("Escape");
  await expect.poll(() => editor.text('[data-block="list"]')).toContain("Image CDN");
  await page.getByRole("button", { name: /^Reorder Image CDN/ }).focus();
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  await page.getByRole("button", { name: /^Up Image CDN/ }).click();
  await page.getByRole("textbox", { name: /^Public name/ }).fill("Images");
  await editor.saved();
  const { monitors } = (await editor.stored()).draft.sections[2].columns[0].blocks[2].props;
  expect(monitors.map((m: { id: string }) => m.id)).toEqual([
    "mon_web",
    "mon_api",
    "mon_cdn",
    "mon_app",
    "mon_mail",
  ]);
  expect(monitors[2].label).toBe("Images");
});

test("uploads an image and uses it", async ({ editor, page }) => {
  await editor.open();
  await editor.click("history", 0.5, 0.2);
  await page.getByRole("button", { name: /^Image\b/ }).click();
  await page.getByRole("button", { name: "Choose image" }).click();
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40" fill="#2f4de0"/></svg>';
  await page
    .getByLabel("Image file")
    .setInputFiles({ name: "notes.txt", mimeType: "text/plain", buffer: Buffer.from("x") });
  await expect(page.getByText("is not a PNG")).toBeVisible();
  await page
    .getByLabel("Image file")
    .setInputFiles({ name: "logo.svg", mimeType: "image/svg+xml", buffer: Buffer.from(svg) });
  await expect.poll(async () => JSON.stringify(await editor.structure())).toContain("blk_");
  await expect
    .poll(() =>
      page
        .locator(".stage iframe")
        .evaluate((el: HTMLIFrameElement) => el.contentDocument!.querySelector("img")?.naturalWidth),
    )
    .toBe(80);
  await editor.saved();
});

test("warns about contrast and unsafe CSS", async ({ editor, page }) => {
  await editor.open();
  await page.keyboard.press("3");
  await page.getByRole("button", { name: "Plum" }).click();
  await expect(page.getByText("Too little contrast")).toHaveCount(0);
  await page.getByRole("textbox", { name: "Muted text", exact: true }).fill("#cccccc");
  await expect(page.getByText(/Muted text on .* has a contrast of 1\.\d:1/)).toBeVisible();
  await page.keyboard.press("Control+s");
  await page.getByRole("button", { name: "Page", exact: true }).click();
  await page.getByLabel("Styles").fill(".page h1 { color: red }\n@import 'https://x.y/z.css';");
  await expect(page.getByText("Line 2:")).toBeVisible();
  await expect(page.getByText("Draft saved")).toBeVisible();
});

test("saves a theme and applies it again", async ({ editor, page }) => {
  await editor.open();
  await page.keyboard.press("3");
  await page.getByRole("button", { name: "Plum" }).click();
  await page.getByRole("button", { name: "Save as theme" }).click();
  await page.getByLabel("Name").fill("House colours");
  await page.getByRole("button", { name: "Save theme" }).click();
  const own = page.getByRole("button", { name: "House colours" });
  await expect(own).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Graphite" }).click();
  await expect(own).toHaveAttribute("aria-pressed", "false");
  await own.click();
  await expect(page.getByRole("button", { name: "Plum" })).toHaveAttribute("aria-pressed", "true");
  await editor.saved();
});

test("half-typed links do not stop saving", async ({ editor, page }) => {
  await editor.open();
  await editor.click("footer");
  await page.getByRole("button", { name: "Add link" }).click();
  await page.getByRole("textbox", { name: "Text of link 1" }).fill("Imprint");
  await page.getByRole("textbox", { name: "Address of link 1" }).fill("acme.example/imp rint");
  await expect(page.getByText("Addresses cannot contain spaces.")).toBeVisible();
  await editor.saved();
  await page.getByRole("textbox", { name: "Address of link 1" }).fill("acme.example/imprint");
  await page.getByRole("textbox", { name: "Address of link 1" }).blur();
  await expect(page.getByRole("textbox", { name: "Address of link 1" })).toHaveValue(
    "https://acme.example/imprint",
  );
  await editor.saved();
  expect((await editor.stored()).draft.sections[4].columns[0].blocks[0].props.links).toHaveLength(1);
});

test.describe("phone", () => {
  test.use({ viewport: { width: 390, height: 780 }, hasTouch: true });
  test("edits through sheets", async ({ editor, page }) => {
    await editor.open();
    const title = await editor.point("title", 0.2);
    await page.touchscreen.tap(title.x, title.y);
    await page.getByRole("button", { name: "Edit", exact: true }).click();
    await page.getByLabel("Text", { exact: true }).fill("On the phone");
    await page.getByRole("button", { name: "Close" }).click();
    await expect.poll(() => editor.text('[data-block="title"] h2')).toBe("On the phone");
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("button", { name: /^Separator/ }).click();
    await expect.poll(async () => (await editor.structure())[2]![0]!.length).toBe(4);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
  });
});

test.describe("tablet", () => {
  test.use({ viewport: { width: 1024, height: 768 }, hasTouch: true });
  test("opens panels over the canvas", async ({ editor, page }) => {
    await editor.open();
    await expect(page.getByRole("complementary", { name: "Add blocks" })).toHaveCount(0);
    const title = await editor.point("title", 0.2);
    await page.touchscreen.tap(title.x, title.y);
    await expect(page.getByRole("complementary", { name: "Properties" })).toBeVisible();
    await page.getByRole("button", { name: "Layers", exact: true }).click();
    await expect(page.getByRole("tree")).toBeVisible();
  });
  test("upright, the inspector covers the canvas only while something is selected", async ({
    editor,
    page,
  }) => {
    await page.setViewportSize({ width: 820, height: 1100 });
    await editor.open();
    const inspector = page.getByRole("complementary", { name: "Properties" });
    await expect(inspector).toHaveCount(0);
    const title = await editor.point("title", 0.2);
    await page.touchscreen.tap(title.x, title.y);
    await expect(inspector).toBeVisible();
    await inspector.getByRole("button", { name: "Close" }).click();
    await expect(inspector).toHaveCount(0);
  });
});
