import { spawn, type ChildProcess } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";

const binary = process.env.MONITORLY_SERVER ?? "../../target/debug/monitorly-server";
const token = "journey-setup-token";
const port = 18123;
const url = `http://127.0.0.1:${port}`;

let server: ChildProcess;
let shop: Server;
let shopStatus = 200;
const data = mkdtempSync(join(tmpdir(), "monitorly-journey-"));

test.beforeAll(async () => {
  shop = createServer((_, res) => res.writeHead(shopStatus).end("hello")).listen(0, "127.0.0.1");
  server = spawn(binary, [], {
    env: {
      ...process.env,
      MONITORLY_DATA_DIR: data,
      MONITORLY_BIND: `127.0.0.1:${port}`,
      MONITORLY_SETUP_TOKEN: token,
    },
    stdio: "inherit",
  });
  await expect
    .poll(() =>
      fetch(`${url}/healthz`).then(
        (r) => r.status,
        () => 0,
      ),
    )
    .toBe(200);
});

test.afterAll(async () => {
  shop.close();
  if (server.exitCode === null) {
    const ended = new Promise((resolve) => server.once("exit", resolve));
    server.kill();
    await ended;
  }
  rmSync(data, { recursive: true, force: true });
});

/** Fails the test on script errors and blocked resources, which a user would only notice as "broken". */
function watch(page: Page) {
  const problems: string[] = [];
  page.on("pageerror", (e) => problems.push(String(e)));
  page.on("console", (m) => {
    // Expected answers such as 401 before signing in are logged by the browser itself.
    // The editor's preview is sandboxed on purpose.
    const expected = /^Failed to load resource|^Blocked script execution in 'about:/;
    if (m.type() === "error" && !expected.test(m.text())) problems.push(m.text());
  });
  return problems;
}

test("from an empty installation to a public incident", async ({ page, browser }) => {
  const problems = watch(page);
  const shot = (name: string) =>
    process.env.JOURNEY_SHOTS
      ? page.screenshot({ path: join(process.env.JOURNEY_SHOTS, `${name}.png`), animations: "disabled" })
      : undefined;

  await test.step("finish the wizard", async () => {
    await page.goto(url);
    await expect(page).toHaveURL(/\/setup/);
    await shot("01-setup");
    await page.getByLabel("Setup token").fill(token);
    await page.getByLabel("Your name").fill("Olive Owner");
    await page.getByLabel("Email").fill("olive@example.com");
    await page.getByLabel("Password").fill("correct horse battery staple");
    await page.getByLabel("Organisation").fill("Example Ltd");
    const main = page.getByRole("main");
    const next = main.getByRole("button", { name: "Continue" });
    const heading = main.getByRole("heading", { level: 2 });
    const privateNetworks = main.getByLabel(/private networks/);
    for (let i = 0; i < 5 && !(await privateNetworks.isVisible()); i++) {
      const before = await heading.textContent();
      await next.click();
      await expect(heading).not.toHaveText(before!);
    }
    await privateNetworks.check();
    await next.click();
    await shot("02-setup-review");
    await main.locator("button[type=submit]").click();
    const done = page.getByRole("link", { name: "Go to the overview" });
    await expect(done).toBeVisible({ timeout: 40_000 });
    await shot("02b-setup-done");
    await done.click();
    await expect(page.getByRole("link", { name: "Monitors" }).first()).toBeVisible();
    await shot("03-empty-overview");
  });

  await test.step("create a monitor", async () => {
    await page.goto(`${url}/monitors/new`);
    await page.getByRole("button", { name: /^HTTP / }).click();
    await page
      .getByLabel("URL", { exact: true })
      .fill(`http://127.0.0.1:${(shop.address() as AddressInfo).port}/`);
    await page.getByLabel("Name", { exact: true }).fill("Shop");
    await page
      .getByRole("button", { name: /^Network/ })
      .or(page.locator("summary", { hasText: "Network" }))
      .first()
      .click();
    await page.getByLabel("Allow private and loopback addresses").check();
    await shot("04-new-monitor");
    await page.getByRole("button", { name: "Create monitor" }).click();
    await expect(page).toHaveURL(/\/monitors\/mon_/);
    await expect(page.getByRole("main").getByText("Up", { exact: true }).first()).toBeVisible();
    await shot("05-monitor-up");
  });

  await test.step("build and publish a status page", async () => {
    await page.goto(`${url}/status-pages`);
    await page.getByRole("button", { name: "Create status page" }).first().click();
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("textbox", { name: "Name" }).fill("Example status");
    await dialog.getByRole("checkbox", { name: /^Shop/ }).check();
    await dialog.getByRole("button", { name: "Create and open editor" }).click();
    await expect(page.getByRole("button", { name: "Publish" })).toBeVisible();
    await expect(page.frameLocator("iframe").first().getByText("Shop").first()).toBeVisible();
    await shot("06-editor");
    await page.getByRole("button", { name: "Publish" }).click();
    const publish = page.getByRole("dialog");
    await publish.getByRole("button", { name: /^Publish/ }).click();
    await expect(publish).toBeHidden();
  });

  // Visitors have no account.
  const visitor = await (await browser.newContext()).newPage();
  const visitorProblems = watch(visitor);
  await visitor.goto(`${url}/status/example-status`);
  await expect(visitor.getByText("Shop").first()).toBeVisible();

  await test.step("an outage becomes visible without a reload", async () => {
    await page.goto(`${url}/monitors`);
    await page.getByRole("link", { name: "Shop" }).click();
    shopStatus = 503;
    await page.getByRole("button", { name: /check now/i }).click();
    await expect(page.getByRole("main").getByText("Down", { exact: true }).first()).toBeVisible();
    await shot("07-monitor-down");
    await page.goto(`${url}/incidents`);
    await expect(page.getByRole("main").getByText("Shop").first()).toBeVisible();
    await page.getByRole("main").getByRole("link", { name: /Shop/ }).first().click();
    await page.getByPlaceholder("What has changed").fill("We are restarting the web servers.");
    await shot("08-incident");
    await page.goto(`${url}/`);
    await shot("09-overview-down");
  });

  await test.step("everything survives a sign-out", async () => {
    await page.context().clearCookies();
    await page.goto(`${url}/monitors`);
    await page.getByLabel("Email").fill("olive@example.com");
    await page.getByLabel("Password").fill("correct horse battery staple");
    await page.getByRole("button", { name: /sign in/i }).click();
    await expect(page.getByRole("link", { name: "Shop" })).toBeVisible();
  });

  await visitor.reload();
  await expect(visitor.getByText("Shop").first()).toBeVisible();
  if (process.env.JOURNEY_SHOTS)
    await visitor.screenshot({ path: join(process.env.JOURNEY_SHOTS, "10-public.png"), fullPage: true });
  expect(problems).toEqual([]);
  expect(visitorProblems).toEqual([]);
});
