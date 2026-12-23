import { expect, expectAccessible, expectNoSidewaysScroll, open, test } from "./fixtures";

const pages = [
  "/",
  "/monitors",
  "/monitors/new",
  "/monitors/mon_api",
  "/monitors/mon_api/edit",
  "/heartbeats",
  "/heartbeats/mon_backup",
  "/status-pages",
  "/status-pages/stp_1",
  "/agents",
  "/agents/agt_fra",
  "/providers",
  "/providers/announcements",
  "/incidents",
  "/incidents/new",
  "/incidents/inc_1",
  "/incidents/maintenance",
  "/notifications",
  "/notifications/rules",
  "/notifications/rules/rul_2",
  "/notifications/deliveries",
  "/plugins",
  "/plugins/marketplace",
  "/plugins/monitorly.weather",
  "/analytics",
  "/settings/profile",
  "/settings/security",
  "/settings/tokens",
  "/settings/organisation",
  "/settings/members",
  "/settings/automations",
  "/settings/automations/aut_1",
  "/settings/secrets",
  "/settings/themes",
  "/settings/retention",
  "/settings/audit",
  "/settings/instance",
  "/settings/email",
  "/settings/users",
  "/settings/system",
];

for (const colorScheme of ["light", "dark"] as const) {
  test.describe(`${colorScheme} theme`, () => {
    test.use({ colorScheme });
    for (const path of pages) {
      test(`${path} is accessible`, async ({ page }) => {
        await open(page, path);
        await expectAccessible(page);
      });
    }
  });
}

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 740 }, hasTouch: true, isMobile: true });
  for (const path of pages) {
    test(`${path} fits`, async ({ page }) => {
      await open(page, path);
      await expectNoSidewaysScroll(page);
      await expectAccessible(page);
    });
  }
  test("the menu leads to other pages", async ({ page }) => {
    await open(page, "/");
    await page.getByRole("button", { name: "Open navigation" }).click();
    await page.getByRole("dialog").getByRole("link", { name: "Agents" }).click();
    await expect(page).toHaveURL("/agents");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
  test("row menus are available", async ({ page }) => {
    await open(page, "/notifications");
    await page
      .getByRole("button", { name: /Actions for Operations|Operations/ })
      .last()
      .click();
    await expect(page.getByRole("menuitem", { name: "Edit" })).toBeVisible();
  });
});

test.describe("signed out", () => {
  test.use({ state: "out" });
  for (const path of [
    "/login",
    "/register",
    "/forgot-password",
    "/reset-password?token=x",
    "/invite?token=x",
  ]) {
    test(`${path} is accessible`, async ({ page }) => {
      await open(page, path);
      await expectAccessible(page);
    });
  }
});

test.describe("without data", () => {
  test.use({ state: "empty" });
  for (const path of [
    "/",
    "/monitors",
    "/heartbeats",
    "/status-pages",
    "/agents",
    "/incidents",
    "/analytics",
  ]) {
    test(`${path} explains what to do`, async ({ page }) => {
      await open(page, path);
      await expect(
        page
          .getByRole("main")
          .getByRole("paragraph")
          .filter({ hasText: /^(No|Nothing)\b/ })
          .first(),
      ).toBeVisible();
      await expectAccessible(page);
    });
  }
});
