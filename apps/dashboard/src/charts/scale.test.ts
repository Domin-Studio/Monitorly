import { expect, it } from "vitest";
import { niceTicks, segments, timeTicks } from "./scale";

const HOUR = 3_600_000;

it("covers the maximum with round steps", () => {
  expect(niceTicks(180)).toEqual([0, 50, 100, 150, 200]);
  expect(niceTicks(0.3, 3)).toEqual([0, 0.1, 0.2, 0.3]);
  expect(niceTicks(0)).toEqual([0, 1]);
  for (const max of [1, 7, 99, 1234, 0.07]) expect(niceTicks(max).at(-1)).toBeGreaterThanOrEqual(max);
});

it("places ticks on local midnight", () => {
  // A zone that is half an hour off shows why the offset matters.
  const offset = () => 5.5 * HOUR;
  const ticks = timeTicks(0, 72 * HOUR, 3, offset);
  expect(ticks.map((t) => (t + offset()) % (24 * HOUR))).toEqual(ticks.map(() => 0));
  expect(ticks.length).toBeGreaterThan(1);
});

it("breaks the line at missing values and missing buckets", () => {
  const at = (n: number, value: number | null = 1) => ({ at: n * 10, value });
  const runs = segments([at(0), at(1), at(2, null), at(3), at(6)], 10);
  expect(runs.map((r) => r.map((p) => p.at))).toEqual([[0, 10], [30], [60]]);
});
