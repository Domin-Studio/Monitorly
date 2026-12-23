/** Undo history over immutable snapshots. */

export interface Entry<T> {
  value: T;
  /** Selected element when the entry was current, restored with it. */
  selection: string | null;
  /** Describes the change that produced this value, e.g. "Move heading". */
  label: string;
}

export interface History<T> {
  past: Entry<T>[];
  present: Entry<T>;
  future: Entry<T>[];
  /** Changes with the same key in quick succession form one step. */
  key: string | null;
  at: number;
}

export const LIMIT = 200;
export const COALESCE_MS = 1000;

export const createHistory = <T>(value: T): History<T> => ({
  past: [],
  present: { value, selection: null, label: "" },
  future: [],
  key: null,
  at: 0,
});

export interface Commit {
  label: string;
  /** Selected after the change. */
  selection: string | null;
  /** Selected when the change was made; undoing it returns there. */
  before?: string | null;
  key?: string;
  now: number;
}

export function commit<T>(h: History<T>, value: T, c: Commit): History<T> {
  if (value === h.present.value) return h;
  const present = { value, selection: c.selection, label: c.label };
  const before = c.before === undefined ? h.present : { ...h.present, selection: c.before };
  const merge = c.key !== undefined && c.key === h.key && c.now - h.at < COALESCE_MS;
  return {
    past: merge ? h.past : [...h.past, before].slice(-LIMIT),
    present,
    future: [],
    key: c.key ?? null,
    at: c.now,
  };
}

export function undo<T>(h: History<T>): History<T> {
  const previous = h.past[h.past.length - 1];
  if (!previous) return h;
  return {
    past: h.past.slice(0, -1),
    present: previous,
    future: [h.present, ...h.future],
    key: null,
    at: 0,
  };
}

export function redo<T>(h: History<T>): History<T> {
  const next = h.future[0];
  if (!next) return h;
  return {
    past: [...h.past, h.present],
    present: next,
    future: h.future.slice(1),
    key: null,
    at: 0,
  };
}

/** Ends coalescing, so the next change starts a new step even with the same key. */
export const seal = <T>(h: History<T>): History<T> => (h.key === null ? h : { ...h, key: null });
