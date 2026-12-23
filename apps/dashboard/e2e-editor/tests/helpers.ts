import { expect, test as base, type Page } from "@playwright/test";

type Point = { x: number; y: number };

/** Drives the editor the way a person does. The canvas is a script-less iframe, so rectangles come from its DOM. */
export class Editor {
  constructor(
    readonly page: Page,
    readonly id: string,
  ) {}

  async open(query = "") {
    await this.page.goto(`/?page=${this.id}${query}`);
    await expect(this.page.getByText("Loading the page")).toHaveCount(0);
    await expect(this.canvas).toBeVisible();
    await this.settled();
  }
  get canvas() {
    return this.page.getByRole("application", { name: "Page canvas" });
  }
  get announcement() {
    return this.page.locator(".editor > [aria-live]");
  }
  async settled() {
    await this.page.waitForLoadState("networkidle");
  }

  /** Rectangle of a section, column or block in page coordinates. */
  async rect(id: string) {
    const rect = await this.page.evaluate((id) => {
      const iframe = document.querySelector<HTMLIFrameElement>(".stage iframe")!;
      const element = iframe.contentDocument!.querySelector(
        `[data-block="${id}"],[data-column="${id}"],[data-section="${id}"]`,
      );
      if (!element) return null;
      const outer = iframe.getBoundingClientRect();
      const zoom = outer.width / iframe.offsetWidth;
      const r = element.getBoundingClientRect();
      return {
        x: outer.left + r.left * zoom,
        y: outer.top + r.top * zoom,
        width: r.width * zoom,
        height: r.height * zoom,
      };
    }, id);
    if (!rect) throw new Error(`${id} is not on the canvas`);
    return rect;
  }
  /** A point inside an element; fractions of its size. */
  async point(id: string, fx = 0.3, fy = 0.5): Promise<Point> {
    const r = await this.rect(id);
    return { x: r.x + r.width * fx, y: r.y + r.height * fy };
  }
  async click(id: string, fx?: number, fy?: number) {
    const p = await this.point(id, fx, fy);
    await this.page.mouse.click(p.x, p.y);
  }
  async drag(from: Point, to: Point, options: { drop?: boolean } = {}) {
    const { mouse } = this.page;
    await mouse.move(from.x, from.y);
    await mouse.down();
    await mouse.move(from.x + 8, from.y + 8, { steps: 3 });
    await mouse.move(to.x, to.y, { steps: 12 });
    if (options.drop !== false) await mouse.up();
  }

  /** Block ids per column per section, from the canvas document. */
  structure(): Promise<string[][][]> {
    return this.page.evaluate(() => {
      const doc = document.querySelector<HTMLIFrameElement>(".stage iframe")!.contentDocument!;
      const ids = (el: Element, name: string) =>
        [...el.querySelectorAll(`[data-${name}]`)].map((e) => [e, e.getAttribute(`data-${name}`)!] as const);
      return ids(doc.documentElement, "section").map(([s]) =>
        ids(s, "column").map(([c]) => ids(c, "block").map(([, id]) => id)),
      );
    });
  }
  /** The draft as stored by the server. */
  async stored() {
    const response = await this.page.request.get(`/api/v1/orgs/org_1/status-pages/${this.id}`);
    return (await response.json()) as {
      draft: any;
      draft_updated_at: number;
      published_version: number | null;
    };
  }
  async saved() {
    await this.page.keyboard.press("Control+s");
    await expect(this.page.getByText("Draft saved")).toBeVisible();
  }
  text(selector: string): Promise<string | null | undefined> {
    return this.page.evaluate(
      (selector) =>
        document.querySelector<HTMLIFrameElement>(".stage iframe")!.contentDocument!.querySelector(selector)
          ?.textContent,
      selector,
    );
  }
}

let counter = 0;
/** Every test gets its own page on the mock server. `prefix: "empty"` starts without content. */
export const test = base.extend<{ prefix: string; editor: Editor }>({
  prefix: ["page", { option: true }],
  editor: async ({ page, prefix }, use, info) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.on("console", (message) => {
      if (message.type() === "error" && !/Failed to load resource|sandboxed/.test(message.text()))
        errors.push(message.text());
    });
    await use(new Editor(page, `${prefix}${info.workerIndex}x${Date.now()}x${counter++}`));
    expect(errors).toEqual([]);
  },
});
export { expect };
