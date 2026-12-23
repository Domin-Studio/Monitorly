/** Same rules as `link_url` in `crates/status-pages/src/html.rs`. Null when visitors could follow it. */
export function linkProblem(url: string): string | null {
  const value = url.trim();
  if (value === "") return null;
  if (/[\s\\]/.test(value)) return "Addresses cannot contain spaces.";
  if (value.startsWith("#") || (value.startsWith("/") && !value.startsWith("//"))) return null;
  if (/^(mailto|tel):.+/i.test(value)) return null;
  if (/^https?:\/\/[^/?#]+/i.test(value) && URL.canParse(value)) return null;
  return /^[\w-]+(\.[\w-]+)+/.test(value)
    ? `Start with https://, e.g. https://${value}`
    : "Enter a full address that starts with https://.";
}

/** Completes a bare domain or email address when the field loses focus. */
export function completeLink(url: string): string {
  const value = url.trim();
  if (/^[^\s@/:]+@[^\s@/:]+\.[^\s@/:]+$/.test(value)) return `mailto:${value}`;
  if (/^[\w-]+(\.[\w-]+)+([/?#]\S*)?$/.test(value)) return `https://${value}`;
  return value;
}
