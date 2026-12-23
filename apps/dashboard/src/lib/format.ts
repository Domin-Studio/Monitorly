import type { Millis } from "./types";

const LOCALE = "en-GB";
const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
let zone = browserZone;
let cache = new Map<string, Intl.DateTimeFormat>();

/** All dates are shown in the user's own zone; an empty or unknown zone falls back to the browser's. */
export function setTimezone(value: string) {
  try {
    zone = value
      ? new Intl.DateTimeFormat(LOCALE, { timeZone: value }).resolvedOptions().timeZone
      : browserZone;
  } catch {
    zone = browserZone;
  }
  cache = new Map();
}
export const timezone = () => zone;

function format(at: Millis | Date, options: Intl.DateTimeFormatOptions): string {
  const key = JSON.stringify(options);
  let formatter = cache.get(key);
  if (!formatter)
    cache.set(key, (formatter = new Intl.DateTimeFormat(LOCALE, { timeZone: zone, ...options })));
  return formatter.format(at);
}

/** 14:05 */
export const time = (at: Millis) => format(at, { hour: "2-digit", minute: "2-digit" });
/** 3 Feb */
export const shortDate = (at: Millis) => format(at, { day: "numeric", month: "short" });
/** 3 Feb 2026 */
export const date = (at: Millis) => format(at, { day: "numeric", month: "short", year: "numeric" });
/** Tue 3 Feb, 14:05, with the year when it is not the current one. */
export function dateTime(at: Millis, now = Date.now()): string {
  const year = format(at, { year: "numeric" });
  const day = format(at, { weekday: "short", day: "numeric", month: "short" }).replace(",", "");
  return `${day}${year === format(now, { year: "numeric" }) ? "" : ` ${year}`}, ${time(at)}`;
}
/** Complete timestamp with seconds and zone, for tooltips. */
export const fullDateTime = (at: Millis) =>
  format(at, {
    day: "numeric",
    month: "long",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    timeZoneName: "short",
  });
/** Calendar dates such as `2026-02-03` carry no zone, so they are formatted as UTC. */
export const calendarDate = (day: string) =>
  new Intl.DateTimeFormat(LOCALE, { timeZone: "UTC", weekday: "short", day: "numeric", month: "short" })
    .format(new Date(`${day}T00:00:00Z`))
    .replace(",", "");
export const sameDay = (a: Millis, b: Millis) => date(a) === date(b);
export function dayHeading(at: Millis, now = Date.now()): string {
  if (sameDay(at, now)) return "Today";
  if (sameDay(at, now - 86_400_000)) return "Yesterday";
  return format(at, { weekday: "long", day: "numeric", month: "long" });
}

const UNITS: [number, string][] = [
  [86_400_000, "d"],
  [3_600_000, "h"],
  [60_000, "min"],
  [1000, "s"],
];

/** Two most significant units: `3 d 4 h`, `12 min`, `45 s`. */
export function duration(ms: number): string {
  if (ms < 1000) return ms <= 0 ? "0 s" : "< 1 s";
  const parts: string[] = [];
  let rest = ms;
  for (const [size, unit] of UNITS) {
    const count = Math.floor(rest / size);
    if (count > 0) parts.push(`${count} ${unit}`);
    else if (parts.length) break;
    rest -= count * size;
    if (parts.length === 2) break;
  }
  return parts.join(" ");
}

export function relative(at: Millis, now: number): string {
  const diff = now - at;
  const abs = Math.abs(diff);
  if (abs < 10_000) return diff >= 0 ? "just now" : "in a moment";
  const [size, unit] = UNITS.find(([s]) => abs >= s) ?? UNITS[3];
  const text = `${Math.floor(abs / size)} ${unit}`;
  return diff >= 0 ? `${text} ago` : `in ${text}`;
}

/** Whole words for settings: `5 minutes`, `1 hour 30 minutes`. */
export function interval(secs: number): string {
  if (secs === 0) return "0 seconds";
  const out: string[] = [];
  let rest = secs;
  for (const [size, unit] of [
    [86400, "day"],
    [3600, "hour"],
    [60, "minute"],
    [1, "second"],
  ] as const) {
    const count = Math.floor(rest / size);
    if (count) out.push(`${count} ${unit}${count === 1 ? "" : "s"}`);
    rest %= size;
  }
  return out.join(" ");
}

export const number = (value: number, digits = 0) =>
  value.toLocaleString(LOCALE, { minimumFractionDigits: digits, maximumFractionDigits: digits });

/** `142 ms`, `1.24 s`; an en dash without a value. */
export function latency(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return "–";
  if (ms >= 10_000) return `${number(ms / 1000, 1)} s`;
  if (ms >= 1000) return `${number(ms / 1000, 2)} s`;
  return `${ms > 0 && ms < 10 ? number(ms, 1) : number(ms)} ms`;
}

/** Rounds down so that 99.996 % never reads as 100 %. */
export function percent(value: number | null | undefined, digits = 2): string {
  if (value === null || value === undefined) return "–";
  if (value >= 100) return "100%";
  const factor = 10 ** digits;
  return `${number(Math.floor(value * factor + 1e-9) / factor, digits)}%`;
}

export function bytes(value: number | null | undefined): string {
  if (value === null || value === undefined) return "–";
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i++;
  }
  return `${number(value, i === 0 || value >= 100 ? 0 : 1)} ${units[i]}`;
}

/** Network rates in bits, as providers quote them; the input is bytes per second. */
export function rate(bytesPerSecond: number): string {
  let bits = bytesPerSecond * 8;
  const units = ["bit/s", "kbit/s", "Mbit/s", "Gbit/s"];
  let i = 0;
  while (bits >= 1000 && i < units.length - 1) {
    bits /= 1000;
    i++;
  }
  return `${bits.toLocaleString(LOCALE, { maximumFractionDigits: i === 0 || bits >= 100 ? 0 : 1 })} ${units[i]}`;
}

export const plural = (count: number, one: string, many = `${one}s`) =>
  `${number(count)} ${count === 1 ? one : many}`;

/** Value for `<input type="datetime-local">` in the user's zone. */
export function toLocalInput(at: Millis): string {
  const parts = Object.fromEntries(
    new Intl.DateTimeFormat("en-CA", {
      timeZone: zone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    })
      .formatToParts(at)
      .map((p) => [p.type, p.value]),
  );
  return `${parts.year}-${parts.month}-${parts.day}T${parts.hour}:${parts.minute}`;
}

/** Inverse of `toLocalInput`; null for incomplete input. */
export function fromLocalInput(text: string): Millis | null {
  // Engines guess a date for fragments such as ":00Z".
  if (!/^\d{4,}-\d\d-\d\dT\d\d:\d\d$/.test(text)) return null;
  const wanted = Date.parse(`${text}:00Z`);
  if (Number.isNaN(wanted)) return null;
  const offset = (at: number) => Date.parse(`${toLocalInput(at)}:00Z`) - Math.floor(at / 60_000) * 60_000;
  // The second pass corrects guesses that land on the other side of a clock change.
  const guess = wanted - offset(wanted);
  return wanted - offset(guess);
}

export function timezones(): string[] {
  const all = Intl.supportedValuesOf("timeZone");
  return all.includes("UTC") ? all : ["UTC", ...all];
}
