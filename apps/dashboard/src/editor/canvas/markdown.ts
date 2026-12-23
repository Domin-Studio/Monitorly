/** Formatting commands for the Markdown field: text in, text and new selection out. */
export interface TextEdit {
  value: string;
  start: number;
  end: number;
}

/** Wraps the selection in `mark`, or unwraps it when it already is. */
export function toggleWrap(value: string, start: number, end: number, mark: string): TextEdit {
  const n = mark.length;
  const outer = value.slice(start - n, start) === mark && value.slice(end, end + n) === mark;
  // A single asterisk inside a double one is bold, not italic.
  const bold = mark === "*" && value[start - 2] === "*" && value[start - 3] !== "*";
  if (outer && start >= n && !bold)
    return {
      value: value.slice(0, start - n) + value.slice(start, end) + value.slice(end + n),
      start: start - n,
      end: end - n,
    };
  return {
    value: value.slice(0, start) + mark + value.slice(start, end) + mark + value.slice(end),
    start: start + n,
    end: end + n,
  };
}

/** Turns the selection into a link and selects the address, ready to be typed over. */
export function insertLink(value: string, start: number, end: number): TextEdit {
  const selected = value.slice(start, end);
  const isUrl = /^https?:\/\/\S+$/.test(selected);
  const label = isUrl ? "link text" : selected || "link text";
  const url = isUrl ? selected : "https://";
  const next = `${value.slice(0, start)}[${label}](${url})${value.slice(end)}`;
  const at = isUrl ? start + 1 : start + label.length + 3;
  return { value: next, start: at, end: at + (isUrl ? label.length : url.length) };
}

/** Adds or removes list markers on every selected line. */
export function toggleList(value: string, start: number, end: number): TextEdit {
  const from = value.lastIndexOf("\n", start - 1) + 1;
  const stop = value.indexOf("\n", end);
  const to = stop < 0 ? value.length : stop;
  const lines = value.slice(from, to).split("\n");
  const listed = lines.every((line) => /^[-*] /.test(line));
  const text = lines.map((line) => (listed ? line.slice(2) : `- ${line}`)).join("\n");
  // A list needs a blank line before it when it follows a paragraph.
  const gap = !listed && from > 1 && value[from - 2] !== "\n" ? "\n" : "";
  return {
    value: value.slice(0, from) + gap + text + value.slice(to),
    start: from + gap.length,
    end: from + gap.length + text.length,
  };
}
