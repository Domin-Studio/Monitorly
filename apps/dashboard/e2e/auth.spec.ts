import { expect, open, test } from "./fixtures";

const EMAIL = "mara@northbeam.example";
const PASSWORD = "correct-horse-81";

test.describe("signed out", () => {
  test.use({ state: "out" });
  test("returns to the requested page after signing in", async ({ page }) => {
    await page.goto("/monitors?tag=production");
    await expect(page).toHaveURL(/\/login\?next=/);
    await page.getByLabel("Email").fill(EMAIL);
    await page.getByLabel("Password", { exact: true }).fill("wrong-password");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("alert")).toBeVisible();
    await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL("/monitors?tag=production");
    await expect(page.getByRole("heading", { name: "Monitors" })).toBeVisible();
  });
  test("cannot be sent to another site", async ({ page }) => {
    await page.goto("/login?next=//evil.example/");
    await page.getByLabel("Email").fill(EMAIL);
    await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
    await expect(page).toHaveURL("/");
  });
});

test.describe("with two-factor authentication", () => {
  test.use({ state: "out-totp" });
  test("asks for the code", async ({ page }) => {
    await page.goto("/login");
    await page.getByLabel("Email").fill(EMAIL);
    await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
    await page.keyboard.press("Enter");
    await page.getByLabel(/code/i).fill("123456");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  });
});

test.describe("first start", () => {
  test.use({ state: "setup" });
  test("the wizard creates the administrator", async ({ page }) => {
    await page.goto("/");
    await expect(page).toHaveURL("/setup");
    await page.getByRole("button", { name: "Continue" }).click();
    await expect(page.getByLabel("Setup token")).toBeFocused();
    await page.getByLabel("Setup token").fill("setup-token");
    await page.getByLabel("Your name").fill("Ada");
    await page.getByLabel("Email").fill("ada@example.com");
    await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
    await page.getByLabel("Organisation").fill("Example");
    for (let step = 0; step < 5; step++) await page.getByRole("button", { name: "Continue" }).click();
    await page.getByRole("button", { name: "Finish setup" }).click();
    await expect(page.getByRole("heading", { name: "Monitorly is ready" })).toBeVisible();
    await page.getByRole("link", { name: "Go to the overview" }).click();
    await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
  });
});

test("signs out", async ({ page }) => {
  await open(page, "/");
  await page.getByRole("button", { name: /Mara Lindqvist/ }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login/);
});
