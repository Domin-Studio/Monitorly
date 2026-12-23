/** Round axis steps (1, 2, 2.5 or 5 times a power of ten) covering 0 to `max`. */
export function niceTicks(max: number, count = 4): number[] {
  if (!(max > 0) || !Number.isFinite(max)) return [0, 1];
  const raw = max / count;
  const magnitude = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * magnitude).find((s) => s >= raw - 1e-9) as number;
  const out: number[] = [];
  for (let i = 0; i * step < max + step - 1e-9; i++) out.push(Number((i * step).toPrecision(12)));
  return out;
}

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
const STEPS = [
  MIN,
  5 * MIN,
  15 * MIN,
  30 * MIN,
  HOUR,
  2 * HOUR,
  3 * HOUR,
  6 * HOUR,
  12 * HOUR,
  DAY,
  2 * DAY,
  7 * DAY,
  14 * DAY,
  30 * DAY,
  90 * DAY,
];

/** Ticks on round local times. `offset` is the zone's distance from UTC at a moment. */
export function timeTicks(from: number, to: number, count: number, offset: (at: number) => number): number[] {
  const step = STEPS.find((s) => (to - from) / s <= count) ?? STEPS[STEPS.length - 1];
  const out: number[] = [];
  for (let local = Math.ceil((from + offset(from)) / step) * step; out.length < 60; local += step) {
    const at = local - offset(local - offset(from));
    if (at > to) break;
    if (at >= from) out.push(at);
  }
  return out;
}

export interface Gapped {
  at: number;
  value: number | null;
}

/** Splits into runs without missing values or missing buckets, so outages never look like a trend. */
export function segments<T extends Gapped>(points: readonly T[], bucketMs: number): T[][] {
  const out: T[][] = [];
  let run: T[] = [];
  let last: number | undefined;
  for (const point of points) {
    if (point.value === null || (last !== undefined && point.at - last > bucketMs * 1.6)) {
      if (run.length) out.push(run);
      run = [];
    }
    if (point.value !== null) run.push(point);
    last = point.at;
  }
  if (run.length) out.push(run);
  return out;
}

export const linePath = (points: readonly [number, number][]) =>
  points.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`).join("");

export function bandPath(points: readonly { x: number; lo: number; hi: number }[]): string {
  if (!points.length) return "";
  const top = points.map((p) => [p.x, p.hi] as [number, number]);
  const bottom = points.map((p) => [p.x, p.lo] as [number, number]).reverse();
  return `${linePath(top)}L${linePath(bottom).slice(1)}Z`;
}

export type DayLevel = "none" | "up" | "partial" | "down";
/** Colour step of one uptime bar. */
export function uptimeLevel(pct: number | null): DayLevel {
  if (pct === null) return "none";
  if (pct >= 100) return "up";
  return pct >= 95 ? "partial" : "down";
}
