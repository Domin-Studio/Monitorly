import { getContext, setContext } from "svelte";
import { all, api, isApiError } from "../lib/api";
import type {
  Asset,
  Monitor,
  MonitorGroup,
  Provider,
  SavedTheme,
  StatusPage,
  StatusPageVersion,
} from "../lib/types";
import { Autosave, SaveError, type SaveState } from "./model/autosave";
import { blockLabel, sectionLabel, starterBlock, type SectionTemplate } from "./model/catalog";
import { sameLayout } from "./model/diff";
import type { Hit, SectionBox } from "./model/geometry";
import { commit, createHistory, redo, seal, undo, type History } from "./model/history";
import * as ops from "./model/ops";
import { normaliseBlock, normaliseLayout, normaliseSection } from "./model/schema";
import { forStorage } from "./model/storage";
import type { Block, BlockType, BoxStyle, Device, Layout, PageSettings, Section, Theme } from "./model/types";

export const DEVICE_WIDTH: Record<Device, number> = { desktop: 1080, tablet: 820, mobile: 390 };
export const DEVICE_NAME: Record<Device, string> = { desktop: "Desktop", tablet: "Tablet", mobile: "Mobile" };

export type PanelId = "add" | "layers" | "theme" | "page" | "history";

export type Selection =
  ({ kind: "block" } & ops.BlockLocation) | { kind: "section"; section: Section; index: number };

/** What the visitor's page is replaced with while an older version is on screen. */
export interface Viewing {
  version: StatusPageVersion;
  layout: Layout;
}

const CLIPBOARD = "monitorly.editor.clipboard";

export class EditorStore {
  readonly base: string;
  readonly path: string;

  page = $state.raw<StatusPage>()!;
  history = $state.raw<History<Layout>>(createHistory(normaliseLayout(null)));
  readonly layout = $derived(this.history.present.value);

  selectedId = $state<string | null>(null);
  hover = $state.raw<Hit>(null);
  /** Block whose text is being edited on the canvas. */
  editing = $state<string | null>(null);
  /** Chosen insertion point for the next block picked from the library. */
  insertAt = $state.raw<ops.BlockTarget | null>(null);

  device = $state<Device>("desktop");
  zoom = $state<number | "fit">("fit");
  scheme = $state<"light" | "dark">("light");
  panel = $state<PanelId | null>("add");
  inspector = $state(true);
  viewing = $state.raw<Viewing | null>(null);

  saveState = $state<SaveState>("saved");
  saveMessage = $state("");
  previewError = $state("");
  announcement = $state("");

  monitors = $state.raw<Monitor[]>([]);
  groups = $state.raw<MonitorGroup[]>([]);
  providers = $state.raw<Provider[]>([]);
  /** Themes of the organisation. */
  themes = $state.raw<SavedTheme[]>([]);
  assets = $state.raw<Asset[] | null>(null);
  /** Layout visitors see now; null when the page was never published. */
  published = $state.raw<Layout | null>(null);

  /** Boxes of the canvas elements in overlay coordinates, kept up to date by the canvas. */
  boxes = $state.raw<SectionBox[]>([]);
  /** Scrolls an element of the canvas into view; set by the canvas. */
  reveal: (id: string) => void = () => {};

  readonly selection = $derived.by((): Selection | null => {
    const id = this.selectedId;
    if (!id) return null;
    const block = ops.findBlock(this.layout, id);
    if (block) return { kind: "block", ...block };
    const section = ops.findSection(this.layout, id);
    return section ? { kind: "section", ...section } : null;
  });
  readonly canUndo = $derived(this.history.past.length > 0);
  readonly canRedo = $derived(this.history.future.length > 0);
  /** The mode the canvas shows; a page with a fixed mode has no choice. */
  readonly shownScheme = $derived(
    this.layout.theme.mode === "auto" ? this.scheme : (this.layout.theme.mode as "light" | "dark"),
  );
  /** A desktop window just wide enough for the page's content, so that it is shown as large as possible. */
  readonly desktopWidth = $derived(Math.max(DEVICE_WIDTH.desktop, this.layout.theme.width + 120));
  readonly hasChanges = $derived(
    this.published === null || !sameLayout(this.published, forStorage(this.layout)),
  );

  readonly #autosave: Autosave<Layout>;
  #savedAt = 0;

  constructor(orgBase: string, pageId: string) {
    this.base = orgBase;
    this.path = `${orgBase}/status-pages/${pageId}`;
    this.#autosave = new Autosave<Layout>({
      save: (layout) => this.#save(layout),
      onState: (state, message) => {
        this.saveState = state;
        this.saveMessage = message;
      },
    });
  }

  // Loading and saving

  async load(): Promise<void> {
    const page = await api.get<StatusPage>(this.path);
    this.#adopt(page);
    this.scheme = this.layout.theme.mode === "dark" ? "dark" : "light";
    await this.loadPublished();
  }

  /** Lists used by pickers. The editor works without them, so a failure only empties the pickers. */
  async loadSources(): Promise<void> {
    const list = <T>(path: string) => all<T>(`${this.base}/${path}`).catch((): T[] => []);
    [this.monitors, this.groups, this.providers, this.themes] = await Promise.all([
      list<Monitor>("monitors"),
      list<MonitorGroup>("groups"),
      list<Provider>("providers"),
      list<SavedTheme>("themes"),
    ]);
  }

  async loadAssets(): Promise<void> {
    this.assets = await all<Asset>(`${this.base}/assets`);
  }

  async loadPublished(): Promise<void> {
    const n = this.page.published_version;
    if (n === null) this.published = null;
    else this.published = normaliseLayout((await this.version(n)).layout);
  }

  version(n: number): Promise<StatusPageVersion> {
    return api.get<StatusPageVersion>(`${this.path}/versions/${n}`);
  }

  #adopt(page: StatusPage): void {
    this.page = page;
    this.#savedAt = page.draft_updated_at;
    this.history = createHistory(normaliseLayout(page.draft));
    this.selectedId = null;
    this.editing = null;
  }

  async #save(layout: Layout): Promise<void> {
    try {
      const saved = await api.put<{ draft_updated_at: number }>(`${this.path}/draft`, {
        layout: forStorage(layout),
        base_updated_at: this.#savedAt,
      });
      this.#savedAt = saved.draft_updated_at;
    } catch (error) {
      if (!isApiError(error)) throw error;
      const offline = error.status === 0 || error.status >= 502 || error.status === 429;
      const reason = offline ? "offline" : error.status === 409 ? "conflict" : "rejected";
      const details = Object.values(error.fields);
      throw new SaveError(reason, details.length ? `${error.message} ${details.join(" ")}` : error.message);
    }
  }

  get clean(): boolean {
    return this.#autosave.clean;
  }
  flush = (): Promise<boolean> => this.#autosave.flush();
  online = (): void => this.#autosave.online();
  stop = (): void => this.#autosave.stop();

  /** Conflict: drop local edits and take the version saved by someone else. */
  async reload(): Promise<void> {
    const page = await api.get<StatusPage>(this.path);
    this.#adopt(page);
    await this.#autosave.resolve(null);
    this.say("Reloaded the latest draft");
  }

  /** Conflict: keep local edits and replace the other version. */
  async overwrite(): Promise<boolean> {
    const page = await api.get<StatusPage>(this.path);
    this.#savedAt = page.draft_updated_at;
    return this.#autosave.resolve(this.layout);
  }

  async publish(note: string): Promise<StatusPageVersion> {
    if (!(await this.flush())) throw new Error(this.saveMessage || "The draft could not be saved.");
    const layout = forStorage(this.layout);
    const version = await api.post<StatusPageVersion>(`${this.path}/publish`, { note });
    this.published = layout;
    this.page = { ...this.page, published_version: version.version, published_at: version.created_at };
    return version;
  }

  /** Restoring is one undoable step, so nothing in the current draft is lost by trying it. */
  async restore(n: number): Promise<void> {
    if (!(await this.flush())) throw new Error(this.saveMessage || "The draft could not be saved.");
    const page = await api.post<StatusPage>(`${this.path}/versions/${n}/restore`);
    this.page = page;
    this.#savedAt = page.draft_updated_at;
    this.viewing = null;
    this.history = commit(this.history, normaliseLayout(page.draft), {
      label: `Restore version ${n}`,
      selection: null,
      now: Date.now(),
    });
    this.selectedId = null;
    this.say(`Restored version ${n} to the draft`);
  }

  // Changing the layout

  say(message: string): void {
    // A trailing space makes repeated messages differ, so they are announced again.
    this.announcement = this.announcement === message ? `${message} ` : message;
  }

  change(next: Layout, label: string, options: { key?: string; select?: string | null } = {}): void {
    if (next === this.layout) return;
    const before = this.selectedId;
    if (options.select !== undefined) this.selectedId = options.select;
    this.history = commit(this.history, next, {
      label,
      selection: this.selectedId,
      before,
      key: options.key,
      now: Date.now(),
    });
    this.#autosave.change(next);
  }

  /** The next change starts a new undo step. */
  seal = (): void => {
    this.history = seal(this.history);
  };

  #travel(next: History<Layout>, message: string): void {
    if (next === this.history) return;
    this.history = next;
    this.editing = null;
    this.selectedId = next.present.selection;
    if (!this.selection) this.selectedId = null;
    this.#autosave.change(this.layout);
    this.say(message);
  }
  undo = (): void => {
    const { label } = this.history.present;
    this.#travel(undo(this.history), `Undid: ${label}`);
  };
  redo = (): void => {
    const label = this.history.future[0]?.label ?? "";
    this.#travel(redo(this.history), `Redid: ${label}`);
  };

  select(id: string | null, options: { reveal?: boolean } = {}): void {
    if (this.selectedId !== id) {
      this.seal();
      this.editing = null;
      this.insertAt = null;
    }
    this.selectedId = id;
    if (id && options.reveal) this.reveal(id);
  }

  labelOf(id: string): string {
    const block = ops.findBlock(this.layout, id);
    if (block) return blockLabel(block.block);
    const found = ops.findSection(this.layout, id);
    return found ? sectionLabel(found.section, found.index) : "";
  }

  props(id: string, patch: object, field = Object.keys(patch).join()): void {
    this.change(ops.updateProps(this.layout, id, patch), `Edit ${this.labelOf(id)}`, {
      key: `${id}.${field}`,
    });
  }
  style(id: string, patch: Partial<BoxStyle>): void {
    this.change(ops.updateStyle(this.layout, id, patch), `Style ${this.labelOf(id)}`, {
      key: `${id}.style.${Object.keys(patch).join()}`,
    });
  }
  theme(patch: Partial<Theme>, field = Object.keys(patch).join()): void {
    this.change(ops.updateTheme(this.layout, patch), "Change theme", { key: `theme.${field}` });
  }
  /** Keeps the current theme for other pages and the dashboard. */
  async saveTheme(name: string): Promise<void> {
    const theme = $state.snapshot(this.layout.theme);
    const saved = await api.post<SavedTheme>(`${this.base}/themes`, { name, theme });
    this.themes = [...this.themes, saved].sort((a, b) => a.name.localeCompare(b.name));
  }
  settings(patch: Partial<PageSettings>): void {
    this.change(ops.updateSettings(this.layout, patch), "Change page settings", {
      key: `settings.${Object.keys(patch).join()}`,
    });
  }

  /** Where a click in the library puts a block: the chosen point, after the selection, or at the end. */
  #defaultTarget(): ops.BlockTarget {
    if (this.insertAt) return this.insertAt;
    const s = this.selection;
    if (s?.kind === "block") return { kind: "slot", columnId: s.column.id, index: s.index + 1 };
    if (s?.kind === "section") {
      const column = s.section.columns.find((c) => c.blocks.length === 0) ?? s.section.columns[0]!;
      return { kind: "slot", columnId: column.id, index: column.blocks.length };
    }
    return { kind: "section", index: this.layout.sections.length };
  }

  insert(type: BlockType, target?: ops.BlockTarget): void {
    this.insertBlock(starterBlock(type), target);
  }

  insertBlock(block: Block, target: ops.BlockTarget = this.#defaultTarget(), verb = "Add"): void {
    const next = ops.insertBlock(this.layout, block, target);
    if (next === this.layout) return;
    this.change(next, `${verb} ${blockLabel(block)}`, { select: block.id });
    this.insertAt = null;
    this.#placed(block.id, verb === "Paste" ? "Pasted" : "Added");
  }

  insertTemplate(template: SectionTemplate, index?: number): void {
    this.insertSection(template.build(), index);
  }

  insertSection(section: Section, index = this.#sectionIndex(), verb = "Add"): void {
    this.change(ops.insertSection(this.layout, section, index), `${verb} section`, { select: section.id });
    this.insertAt = null;
    this.#placed(section.id, verb === "Paste" ? "Pasted" : "Added");
  }

  #sectionIndex(): number {
    if (this.insertAt?.kind === "section") return this.insertAt.index;
    const s = this.selection;
    if (!s) return this.layout.sections.length;
    return (s.kind === "block" ? s.sectionIndex : s.index) + 1;
  }

  /** Announces where an element ended up and brings it into view. */
  #placed(id: string, verb: string): void {
    const label = this.labelOf(id);
    const at = ops.findBlock(this.layout, id);
    if (at) {
      const column = at.section.columns.length > 1 ? `, column ${at.columnIndex + 1}` : "";
      this.say(
        `${verb} ${label}: position ${at.index + 1} of ${at.column.blocks.length}${column}, section ${at.sectionIndex + 1} of ${this.layout.sections.length}`,
      );
    } else {
      const found = ops.findSection(this.layout, id);
      if (found) this.say(`${verb} ${label}: section ${found.index + 1} of ${this.layout.sections.length}`);
    }
    this.reveal(id);
  }

  moveBlock(id: string, target: ops.BlockTarget): void {
    const next = ops.moveBlock(this.layout, id, target);
    if (next === this.layout) return;
    this.change(next, `Move ${this.labelOf(id)}`, { select: id });
    this.#placed(id, "Moved");
  }

  moveSection(id: string, index: number): void {
    const next = ops.moveSection(this.layout, id, index);
    if (next === this.layout) return;
    this.change(next, `Move ${this.labelOf(id)}`, { select: id });
    this.#placed(id, "Moved");
  }

  /** Keyboard and toolbar moves of the selected element. */
  step(delta: -1 | 1): void {
    const s = this.selection;
    if (!s) return;
    if (s.kind === "section") {
      const index = delta < 0 ? s.index - 1 : s.index + 2;
      if (index < 0 || index > this.layout.sections.length)
        this.say(delta < 0 ? "Already first" : "Already last");
      else this.moveSection(s.section.id, index);
      return;
    }
    const target = ops.stepTarget(this.layout, s.block.id, delta);
    if (target) this.moveBlock(s.block.id, target);
    else this.say(delta < 0 ? "Already at the top" : "Already at the bottom");
  }

  sidestep(delta: -1 | 1): void {
    const s = this.selection;
    if (s?.kind !== "block") return;
    const target = ops.sideTarget(this.layout, s.block.id, delta);
    if (target) this.moveBlock(s.block.id, target);
    else this.say(delta < 0 ? "No column to the left" : "No column to the right");
  }

  duplicate(id = this.selectedId): void {
    if (!id) return;
    const copy = ops.duplicateBlock(this.layout, id) ?? ops.duplicateSection(this.layout, id);
    if (!copy) return;
    this.change(copy.layout, `Duplicate ${this.labelOf(id)}`, { select: copy.id });
    this.#placed(copy.id, "Duplicated");
  }

  remove(id = this.selectedId): void {
    if (!id) return;
    const label = this.labelOf(id);
    const block = ops.findBlock(this.layout, id);
    let next: Layout;
    let select: string | null;
    if (block) {
      next = ops.removeBlock(this.layout, id);
      const { blocks } = block.column;
      select = (blocks[block.index + 1] ?? blocks[block.index - 1])?.id ?? block.section.id;
    } else {
      const found = ops.findSection(this.layout, id);
      if (!found) return;
      next = ops.removeSection(this.layout, id);
      select = (next.sections[found.index] ?? next.sections[found.index - 1])?.id ?? null;
    }
    this.change(next, `Delete ${label}`, { select });
    this.say(`Deleted ${label}`);
  }

  rename(id: string, name: string): void {
    this.change(ops.renameSection(this.layout, id, name), "Rename section", { key: `${id}.name` });
  }

  setColumns(sectionId: string, spans: number[]): void {
    this.change(ops.setColumns(this.layout, sectionId, spans), "Change columns");
    this.say(spans.length === 1 ? "One column" : `${spans.length} columns, widths ${spans.join(", ")} of 12`);
  }
  moveColumn(id: string, delta: -1 | 1): void {
    this.change(ops.moveColumn(this.layout, id, delta), "Move column");
  }
  removeColumn(id: string): void {
    this.change(ops.removeColumn(this.layout, id), "Remove column");
  }
  resizeColumns(sectionId: string, divider: number, left: number): void {
    this.change(ops.resizeColumns(this.layout, sectionId, divider, left), "Resize columns", {
      key: `${sectionId}.divider${divider}`,
    });
  }

  // Clipboard. Kept in local storage, so sections can be copied between pages and tabs without
  // asking for clipboard permission.

  copy(id = this.selectedId): boolean {
    if (!id) return false;
    const block = ops.findBlock(this.layout, id)?.block;
    const section = ops.findSection(this.layout, id)?.section;
    if (!block && !section) return false;
    localStorage.setItem(CLIPBOARD, JSON.stringify(block ? { block } : { section }));
    this.say(`Copied ${this.labelOf(id)}`);
    return true;
  }
  cut(): void {
    if (this.copy()) this.remove();
  }
  paste(): void {
    try {
      const stored = JSON.parse(localStorage.getItem(CLIPBOARD) ?? "null") as {
        block?: unknown;
        section?: unknown;
      } | null;
      const block = stored?.block ? normaliseBlock(stored.block) : null;
      if (block) this.insertBlock(ops.cloneBlock(block), undefined, "Paste");
      else if (stored?.section)
        this.insertSection(ops.cloneSection(normaliseSection(stored.section)), undefined, "Paste");
      else this.say("Nothing to paste");
    } catch {
      this.say("Nothing to paste");
    }
  }

  // Walking the page by keyboard

  /** Next or previous element in document order, sections included. */
  walk(delta: -1 | 1): void {
    const order = this.layout.sections.flatMap((s) => [
      s.id,
      ...s.columns.flatMap((c) => c.blocks.map((b) => b.id)),
    ]);
    if (order.length === 0) return;
    const at = this.selectedId ? order.indexOf(this.selectedId) : delta > 0 ? -1 : order.length;
    const next = order[at + delta];
    if (!next) return;
    this.select(next, { reveal: true });
    this.say(this.describe(next));
  }

  describe(id: string): string {
    const at = ops.findBlock(this.layout, id);
    if (at) return `${this.labelOf(id)}, block ${at.index + 1} of ${at.column.blocks.length}`;
    const found = ops.findSection(this.layout, id);
    return found ? `${this.labelOf(id)}, section ${found.index + 1} of ${this.layout.sections.length}` : "";
  }

  selectParent(): void {
    const s = this.selection;
    this.select(s?.kind === "block" ? s.section.id : null);
  }
}

const KEY = Symbol("editor");
export const provideEditor = (store: EditorStore): EditorStore => setContext(KEY, store);
export const useEditor = (): EditorStore => getContext<EditorStore>(KEY);
