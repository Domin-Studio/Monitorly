import { expect, it } from "vitest";
import { DEFAULT_LAYOUT, move, parseLayout, serializeLayout } from "./overview";

it("reads back what it stores", () => {
  const layout = [
    { id: "monitors", span: 12 as const },
    { id: "plugin:a.b:levels", span: 4 as const },
  ];
  expect(parseLayout(JSON.parse(JSON.stringify(serializeLayout(layout))))).toEqual(layout);
});

it("survives malformed layouts", () => {
  for (const value of [null, undefined, "x", {}, { widgets: 3 }])
    expect(parseLayout(value)).toEqual(DEFAULT_LAYOUT);
  expect(
    parseLayout({ widgets: [null, { id: "gone" }, { id: "events", span: 5 }, { id: "events", span: 4 }] }),
  ).toEqual([{ id: "events", span: 6 }]);
});

it("keeps an empty overview empty", () => expect(parseLayout({ widgets: [] })).toEqual([]));

it("moves within bounds", () => {
  expect(move([1, 2, 3], 0, 2)).toEqual([2, 3, 1]);
  expect(move([1, 2, 3], 0, -1)).toEqual([1, 2, 3]);
});
