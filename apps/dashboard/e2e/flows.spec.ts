import { expect, expectAccessible, open, test } from "./fixtures";

test("creates an HTTP monitor after testing it", async ({ page }) => {
  await open(page, "/monitors");
  await page.getByRole("link", { name: "Create monitor" }).click();
  await page.getByRole("button", { name: /^HTTP / }).click();
  await page.getByRole("button", { name: "Create monitor" }).click();
  await expect(page.getByText("Enter a URL.")).toBeVisible();
  await page.getByLabel("URL", { exact: true }).fill("https://www.shop.example/health");
  await expect(page.getByLabel("Name", { exact: true })).toHaveValue("shop.example");
  await page.getByRole("button", { name: "Test now" }).click();
  await expect(
    page
      .getByRole("status")
      .or(page.getByText(/Status 200|\d+ ms/))
      .first(),
  ).toBeVisible();
  await page.getByRole("button", { name: "Create monitor" }).click();
  await expect(page).toHaveURL(/\/monitors\/mon_/);
  await expect(page.getByRole("heading", { level: 1, name: "shop.example" })).toBeVisible();
});

test("filters monitors and keeps the filter in the address", async ({ page }) => {
  await open(page, "/monitors");
  await page.getByRole("searchbox").fill("database");
  await expect(page.getByRole("link", { name: "Primary database" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Website" })).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole("searchbox")).toHaveValue("database");
});

test("shows heartbeat credentials once", async ({ page }) => {
  await open(page, "/monitors/new?type=heartbeat");
  await page.getByLabel("Name", { exact: true }).fill("Weekly report");
  await page.getByRole("button", { name: "Create monitor" }).click();
  await expect(page).toHaveURL(/\/heartbeats\/mon_/);
  const code = page.locator("pre").first();
  await expect(code).toContainText("mhb_");
  await page.reload();
  await expect(code).toContainText("YOUR_HEARTBEAT_TOKEN");
});

test("creates a notification channel", async ({ page }) => {
  await open(page, "/notifications");
  await page.getByRole("button", { name: "Create channel" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("button", { name: /PagerDuty/ })).toBeVisible();
  await expectAccessible(page);
  await dialog.getByRole("button", { name: /^Telegram/ }).click();
  await dialog.getByRole("button", { name: "Create channel" }).click();
  await expect(dialog.getByText("This is required.")).toHaveCount(2);
  await dialog.getByLabel("Name").fill("Night shift");
  await dialog.getByLabel("Bot token").fill("123:abc");
  await dialog.getByLabel("Chat ID").fill("-100200");
  await dialog.getByRole("button", { name: "Send test" }).click();
  await expect(dialog.getByText("Test message delivered.")).toBeVisible();
  await dialog.getByRole("button", { name: "Create channel" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("cell", { name: "Night shift", exact: true })).toBeVisible();
});

test("builds an escalation rule", async ({ page }) => {
  await open(page, "/notifications/rules/new");
  await page.getByLabel("Name", { exact: true }).fill("Payments");
  await page.getByRole("checkbox", { name: /^Operations/ }).check();
  await page.getByRole("button", { name: "Add escalation step" }).click();
  await page
    .getByRole("checkbox", { name: /^On call/ })
    .last()
    .check();
  await page.getByRole("button", { name: "Create rule" }).click();
  await expect(page).toHaveURL("/notifications/rules");
  await expect(page.getByRole("link", { name: "Payments" })).toBeVisible();
});

test("posts an incident update", async ({ page }) => {
  await open(page, "/incidents/inc_1");
  await page.getByPlaceholder("What has changed").fill("The fix is rolled out.");
  await page.getByRole("radio", { name: "Monitoring" }).check();
  await page.getByRole("button", { name: "Post update" }).click();
  await expect(page.getByText("The fix is rolled out.")).toBeVisible();
});

test("creates a status page and opens the editor", async ({ page }) => {
  await open(page, "/status-pages");
  await page.getByRole("button", { name: "Create status page" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("textbox", { name: "Name" }).fill("Café status");
  await expect(dialog.getByLabel("Address")).toHaveValue("cafe-status");
  await dialog.getByRole("checkbox", { name: /^Website/ }).check();
  await dialog.getByRole("button", { name: "Create and open editor" }).click();
  await expect(page).toHaveURL(/\/status-pages\/stp_\w+\/edit/);
  await expect(page.getByRole("button", { name: "Publish" })).toBeVisible();
});

test("shows the address of a webhook after the first save", async ({ page }) => {
  await open(page, "/settings/automations/new");
  await page.getByLabel("Name", { exact: true }).fill("Deployment hook");
  await page.getByRole("radio", { name: "When called" }).check();
  await page.getByRole("button", { name: "Add step" }).click();
  await page.getByRole("menuitem", { name: "Resolve the incident" }).click();
  await page.getByRole("button", { name: /automation$/ }).click();
  const dialog = page.getByRole("dialog", { name: "Address of the webhook" });
  await expect(dialog).toContainText("/api/v1/hooks/");
  await dialog.getByRole("button").last().click();
  await expect(dialog).toBeHidden();
});

test("asks before leaving unsaved changes", async ({ page }) => {
  await open(page, "/monitors/mon_api/edit");
  await page.getByLabel("Name", { exact: true }).fill("Renamed");
  await page.getByRole("link", { name: "Agents" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: /Stay|Keep|Cancel/ }).click();
  await expect(page).toHaveURL("/monitors/mon_api/edit");
  await expect(page.getByLabel("Name", { exact: true })).toHaveValue("Renamed");
});

test("installs a plugin only with the chosen permissions", async ({ page }) => {
  await open(page, "/plugins/marketplace");
  await page.getByRole("button", { name: "Install" }).first().click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("checkbox", { name: /private network/ })).not.toBeChecked();
  await dialog.getByRole("button", { name: "Install plugin" }).click();
  await expect(dialog).toBeHidden();
});

test("reads a data source of a plugin", async ({ page }) => {
  await open(page, "/plugins/monitorly.weather");
  await page.getByRole("button", { name: "Read Cartridges" }).click();
  await expect(page.getByRole("cell", { name: "hall-2", exact: true })).toBeVisible();
});

test("finds pages and monitors with the keyboard", async ({ page }) => {
  await open(page, "/");
  await page.keyboard.press("Control+k");
  await page.keyboard.type("checkout");
  await expect(page.getByRole("option", { name: /Checkout flow/ })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Checkout flow" })).toBeVisible();
});

test("rearranges the overview", async ({ page }) => {
  await open(page, "/");
  await page.getByRole("button", { name: "Customise" }).click();
  await page.getByRole("button", { name: "Add panel" }).click();
  await expect(page.getByRole("menuitem").or(page.getByRole("dialog")).first()).toBeVisible();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /Move Monitors (left|earlier|forward|before)/ }).click();
  await page.getByRole("button", { name: "Save layout" }).click();
  await expect(page.getByRole("button", { name: "Customise" })).toBeVisible();
  const titles = async () =>
    (await page.getByRole("heading", { level: 2 }).allTextContents()).map((t) => t.trim());
  const saved = await titles();
  await page.reload();
  await expect(page.getByRole("heading", { level: 2 }).first()).toBeVisible();
  await expect.poll(titles).toEqual(saved);
});

test("remembers the chosen theme", async ({ page }) => {
  await open(page, "/settings/profile");
  await page.getByRole("radio", { name: "Dark" }).check();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
});

test("a theme of one's own colours the dashboard", async ({ page }) => {
  const token = (name: string) =>
    page.evaluate((n) => document.documentElement.style.getPropertyValue(n), name);
  await open(page, "/settings/themes");
  await page.getByRole("button", { name: "New theme" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Save theme" }).click();
  await expect(dialog.getByText("Enter a name.")).toBeVisible();
  await dialog.getByLabel("Name").fill("Coral");
  await dialog.getByRole("textbox", { name: "Accent and links", exact: true }).fill("#b3261e");
  await expectAccessible(page);
  await dialog.getByRole("button", { name: "Save theme" }).click();
  await expect(dialog).toBeHidden();

  await page.getByRole("button", { name: "Actions for Coral" }).click();
  await page.getByRole("menuitem", { name: "Use in this browser" }).click();
  await expect.poll(() => token("--accent")).toBe("#b3261e");
  await page.reload();
  // Set before the application starts, so that the default colours never flash.
  expect(await token("--accent")).toBe("#b3261e");

  await page.getByRole("button", { name: "Actions for Coral" }).click();
  const download = page.waitForEvent("download");
  await page.getByRole("menuitem", { name: "Export" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe("coral.json");
  await page.locator("input[type=file]").setInputFiles(await file.path());
  await expect(page.getByRole("button", { name: "Actions for Coral" })).toHaveCount(2);

  await open(page, "/settings/profile");
  await page.getByLabel("Colours").selectOption({ label: "Monitorly" });
  await expect.poll(() => token("--accent")).toBe("");
});

test("an administrator sets the colours for everyone", async ({ page }) => {
  await open(page, "/settings/themes");
  await page.getByRole("button", { name: "Actions for Lagoon" }).click();
  await page.getByRole("menuitem", { name: "Use as default for everyone" }).click();
  await expect
    .poll(() => page.evaluate(() => document.documentElement.style.getPropertyValue("--accent")))
    .toBe("#0b7285");
  await expectAccessible(page);
  await open(page, "/");
  await expectAccessible(page);
});

test("follows changes sent by the server", async ({ page }) => {
  await open(page, "/monitors/mon_api");
  await page.getByRole("button", { name: "Pause" }).click();
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();
});

test.describe("as a viewer", () => {
  test.use({ state: "viewer" });
  test("shows everything but offers no changes", async ({ page }) => {
    for (const path of ["/monitors", "/monitors/mon_api", "/status-pages", "/notifications", "/incidents"]) {
      await open(page, path);
      await expect(
        page.getByRole("main").getByRole("button", { name: /^(Create|Delete|Pause|Edit|Report)/ }),
      ).toHaveCount(0);
      await expect(page.getByRole("main").getByRole("link", { name: /^(Create|Edit|Report)/ })).toHaveCount(
        0,
      );
    }
  });
});

test("explains missing pages", async ({ page }) => {
  await page.goto("/nowhere");
  await expect(page.getByText("Page not found")).toBeVisible();
  await page.goto("/monitors/none");
  await expect(page.getByText("Not found")).toBeVisible();
});
