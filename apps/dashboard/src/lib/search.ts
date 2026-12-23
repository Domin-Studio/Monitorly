/**
 * Scores how well `text` matches `query`: every word must occur, matches at word starts and at the
 * beginning rank higher. Returns 0 for no match.
 */
export function score(text: string, query: string): number {
  const haystack = text.toLowerCase();
  let total = 0;
  for (const word of query.toLowerCase().split(/\s+/).filter(Boolean)) {
    const index = haystack.indexOf(word);
    if (index < 0) return 0;
    total += index === 0 ? 3 : /[^a-z0-9]/.test(haystack[index - 1]) ? 2 : 1;
  }
  return total || 1;
}
