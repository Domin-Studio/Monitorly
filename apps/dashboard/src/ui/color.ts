/** Normalises `#rgb`, `rrggbb` and similar input to `#rrggbb` or `#rrggbbaa`; null when invalid. */
export function parseHex(input: string): string | null {
  let hex = input.trim().replace(/^#/, "").toLowerCase();
  if (/^[0-9a-f]{3,4}$/.test(hex)) hex = [...hex].map((c) => c + c).join("");
  return /^([0-9a-f]{6}|[0-9a-f]{8})$/.test(hex) ? `#${hex}` : null;
}

export const opaque = (hex: string) => hex.slice(0, 7);

export const alphaOf = (hex: string) => (hex.length === 9 ? parseInt(hex.slice(7), 16) / 255 : 1);

export function withAlpha(hex: string, alpha: number): string {
  if (alpha >= 1) return opaque(hex);
  return (
    opaque(hex) +
    Math.round(Math.max(0, alpha) * 255)
      .toString(16)
      .padStart(2, "0")
  );
}
