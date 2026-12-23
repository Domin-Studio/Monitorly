import { expect, it } from "vitest";
import { bucketOf, outageRanges, toChart } from "./series";
import type { SeriesPoint } from "./types";

const point = (at: number, checks: number, failures: number): SeriesPoint =>
  ({ at, checks, failures, avg_ms: 10, min_ms: 5, max_ms: 20 }) as SeriesPoint;

it("finds the bucket size despite gaps", () => {
  expect(bucketOf([point(0, 1, 0), point(300, 1, 0), point(400, 1, 0)])).toBe(100);
  expect(bucketOf([])).toBe(60_000);
});

it("joins neighbouring outages and ignores partial failures", () => {
  const points = [point(0, 2, 2), point(100, 2, 2), point(200, 2, 1), point(300, 0, 0), point(400, 1, 1)];
  expect(outageRanges(points, 100)).toEqual([
    { from: 0, to: 200 },
    { from: 400, to: 500 },
  ]);
});

it("notes failed checks", () => {
  expect(toChart([point(0, 3, 1)])[0]).toEqual({
    at: 0,
    value: 10,
    min: 5,
    max: 20,
    note: "1 failed check of 3",
  });
});
