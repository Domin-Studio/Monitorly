export interface CssWarning {
  line: number;
  message: string;
}

const ALLOWED_AT = new Set(["media", "supports", "container", "keyframes", "-webkit-keyframes"]);

/**
 * Explains what the server's sanitiser removes (`crates/status-pages/src/css.rs`). Advisory only: the
 * server decides, this shows the reason next to the field.
 */
export function checkCss(source: string): CssWarning[] {
  const warnings: CssWarning[] = [];
  // Blank comments and keep line breaks, so line numbers stay right.
  const css = source.replace(/\/\*[\s\S]*?(\*\/|$)/g, (c) => c.replace(/[^\n]/g, " "));
  const lineAt = (index: number) => css.slice(0, index).split("\n").length;
  const each = (pattern: RegExp, message: (m: RegExpMatchArray) => string | null) => {
    for (const match of css.matchAll(pattern)) {
      const text = message(match);
      if (text) warnings.push({ line: lineAt(match.index), message: text });
    }
  };

  each(/@([\w-]+)/g, ([, name]) => {
    const at = name!.toLowerCase();
    if (ALLOWED_AT.has(at)) return null;
    if (at === "import" || at === "font-face") return `@${at} is removed: pages load no other files.`;
    return `@${at} is not supported and is removed.`;
  });
  each(/\burl\(\s*(['"]?)([^'")]*)\1\s*\)/gi, ([, , url]) =>
    /^\/assets\/[\w./-]+$/.test(url!) ? null : "Only uploaded images (/assets/…) can be used in url().",
  );
  each(/\bposition\s*:\s*(fixed|var\()/gi, () => "position: fixed is removed: it could cover the page.");
  each(/\b(expression|image-set|image|element|attr)\s*\(/gi, ([, name]) => `${name}() is not allowed.`);
  each(/&/g, () => "Nested rules with & are not supported.");

  let depth = 0;
  for (const [i, char] of [...css.replace(/"[^"\n]*"|'[^'\n]*'/g, (s) => " ".repeat(s.length))].entries()) {
    if (char === "{") depth++;
    else if (char === "}" && --depth < 0) {
      warnings.push({ line: lineAt(i), message: "There is a closing brace without an opening one." });
      depth = 0;
    }
  }
  if (depth > 0) warnings.push({ line: css.split("\n").length, message: "A closing brace is missing." });
  return warnings.sort((a, b) => a.line - b.line);
}
