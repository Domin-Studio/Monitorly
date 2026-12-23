import { plural } from "./format";
import type { SeriesPoint } from "./types";

/** Bucket size for responses that do not state one: the smallest distance between points. */
export function bucketOf(points: readonly SeriesPoint[]): number {
  let smallest = Infinity;
  for (let i = 1; i < points.length; i++) smallest = Math.min(smallest, points[i].at - points[i - 1].at);
  return Number.isFinite(smallest) ? smallest : 60_000;
}

export const toChart = (points: readonly SeriesPoint[], band = true) =>
  points.map((p) => ({
    at: p.at,
    value: p.avg_ms,
    ...(band ? { min: p.min_ms, max: p.max_ms } : {}),
    note: p.failures ? `${plural(p.failures, "failed check")} of ${p.checks}` : undefined,
  }));

/** Consecutive buckets in which every check failed. */
export function outageRanges(points: readonly SeriesPoint[], bucketMs: number) {
  const out: { from: number; to: number }[] = [];
  for (const p of points) {
    if (!p.checks || p.failures < p.checks) continue;
    const last = out.at(-1);
    if (last && p.at - last.to <= bucketMs * 0.1) last.to = p.at + bucketMs;
    else out.push({ from: p.at, to: p.at + bucketMs });
  }
  return out;
}
