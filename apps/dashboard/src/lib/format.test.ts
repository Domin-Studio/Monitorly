import { afterEach, describe, expect, it } from "vitest";
import {
  bytes,
  dateTime,
  dayHeading,
  duration,
  fromLocalInput,
  interval,
  latency,
  percent,
  rate,
  relative,
  setTimezone,
  timezone,
  toLocalInput,
} from "./format";

const at = (iso: string) => Date.parse(iso);
afterEach(() => setTimezone(""));

describe("dates", () => {
  it("uses the chosen zone and mentions other years", () => {
    setTimezone("Asia/Tokyo");
    const now = at("2026-06-01T00:00:00Z");
    expect(dateTime(at("2026-02-03T20:05:00Z"), now)).toBe("Wed 4 Feb, 05:05");
    expect(dateTime(at("2025-02-03T20:05:00Z"), now)).toBe("Tue 4 Feb 2025, 05:05");
  });
  it("falls back to the browser's zone for unknown names", () => {
    const own = timezone();
    setTimezone("Mars/Olympus");
    expect(timezone()).toBe(own);
  });
  it("names today and yesterday by the user's calendar", () => {
    setTimezone("America/New_York");
    const now = at("2026-03-02T03:00:00Z");
    expect(dayHeading(at("2026-03-01T06:00:00Z"), now)).toBe("Today");
    expect(dayHeading(at("2026-03-01T04:00:00Z"), now)).toBe("Yesterday");
    expect(dayHeading(at("2026-02-20T12:00:00Z"), now)).toBe("Friday 20 February");
  });
  it("converts input values on both sides of a clock change", () => {
    setTimezone("Europe/Berlin");
    for (const iso of ["2026-03-29T00:30:00Z", "2026-03-29T01:30:00Z", "2026-07-01T10:00:00Z"]) {
      expect(fromLocalInput(toLocalInput(at(iso)))).toBe(at(iso));
    }
    expect(toLocalInput(at("2026-03-29T01:30:00Z"))).toBe("2026-03-29T03:30");
    for (const text of ["", "2026-03", "2026-13-01T10:00"]) expect(fromLocalInput(text)).toBeNull();
  });
});

describe("durations", () => {
  it.each([
    [0, "0 s"],
    [400, "< 1 s"],
    [45_000, "45 s"],
    [3_600_000, "1 h"],
    [3_605_000, "1 h"],
    [273_600_000, "3 d 4 h"],
  ])("formats %i ms", (ms, text) => expect(duration(ms)).toBe(text));
  it("speaks of the past and the future", () => {
    expect(relative(0, 5_000)).toBe("just now");
    expect(relative(0, 180_000)).toBe("3 min ago");
    expect(relative(7_200_000, 0)).toBe("in 2 h");
  });
  it("writes settings in words", () => {
    expect(interval(60)).toBe("1 minute");
    expect(interval(5400)).toBe("1 hour 30 minutes");
  });
});

describe("numbers", () => {
  it("never rounds an outage away", () => {
    expect(percent(99.9999)).toBe("99.99%");
    expect(percent(100)).toBe("100%");
    expect(percent(99.95)).toBe("99.95%");
    expect(percent(null)).toBe("–");
  });
  it("picks readable units", () => {
    expect(latency(4.24)).toBe("4.2 ms");
    expect(latency(0)).toBe("0 ms");
    expect(latency(1240)).toBe("1.24 s");
    expect(latency(null)).toBe("–");
    expect(bytes(1536)).toBe("1.5 KiB");
    expect(rate(1_250_000)).toBe("10 Mbit/s");
  });
});
