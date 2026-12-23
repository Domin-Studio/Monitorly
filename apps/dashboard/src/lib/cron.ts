/** The five fields of a cron expression, or null when the number of fields or a character is wrong. The server has the final say. */
export function cronParts(expression: string): string[] | null {
  const parts = expression.trim().split(/\s+/);
  return parts.length === 5 && parts.every((p) => /^[\d*,/\-a-z?#]+$/i.test(p)) ? parts : null;
}
