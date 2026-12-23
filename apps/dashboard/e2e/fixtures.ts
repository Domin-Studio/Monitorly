import { test as base, expect, type Page } from "@playwright/test";
import AxeBuilder from "./axe";

interface Options {
  /** Words that select the starting data of the mock: `out`, `setup`, `totp`, `empty`, `viewer`, `editor`. */
  state: string;
}

// Refused requests are part of the tests. Playwright's recorder tries to enter the editor's sandboxed preview.
const EXPECTED = /the server responded with a status|frame is sandboxed and the 'allow-scripts'/;

export const test = base.extend<Options & { problems: string[] }>({
  state: ["", { option: true }],
  // Every test gets its own copy of the data, and fails on page errors and policy violations.
  problems: [
    async ({ context, page, state, baseURL }, use, info) => {
      const name = [state, "test", info.testId, info.retry, info.repeatEachIndex].filter(Boolean).join("-");
      await context.addCookies([{ name: "mock_state", value: name, url: baseURL }]);
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(error.message));
      page.on("console", (message) => {
        if (message.type() !== "error" || EXPECTED.test(message.text())) return;
        problems.push(message.text());
      });
      await use(problems);
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});

/** Opens a page of the application and waits until its content has replaced the placeholders. */
export async function open(page: Page, path: string) {
  await page.goto(path);
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(page.locator("[aria-busy=true], .skeleton")).toHaveCount(0);
}

export async function expectAccessible(page: Page) {
  expect(await AxeBuilder(page)).toEqual([]);
}
export async function expectNoSidewaysScroll(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
}
export { expect };
