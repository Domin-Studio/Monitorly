import { tick } from "svelte";
import { toast } from "../ui/toast.svelte";
import { fieldErrors } from "./api";

/** Busy flag, field messages and error reporting shared by all forms. */
export class Form {
  busy = $state(false);
  errors = $state<Record<string, string>>({});
  /** Error that belongs to no visible field. */
  message = $state("");

  constructor(private readonly options: { inline?: boolean } = {}) {}

  /** Runs `action` unless `problems` has entries. Returns whether it succeeded. */
  async submit(
    action: () => Promise<unknown>,
    problems: Record<string, string | false | undefined> = {},
  ): Promise<boolean> {
    if (this.busy) return false;
    this.message = "";
    this.errors = Object.fromEntries(Object.entries(problems).filter(([, text]) => text)) as Record<
      string,
      string
    >;
    if (Object.keys(this.errors).length) {
      await this.#focusFirst();
      return false;
    }
    this.busy = true;
    try {
      await action();
      return true;
    } catch (error) {
      this.errors = fieldErrors(error);
      const text = (error as Error).message;
      if (this.options.inline) this.message = text;
      const shown = await this.#focusFirst();
      // A message for a field that is not on screen would otherwise be lost.
      const named = Object.keys(this.errors).length;
      if (!this.options.inline && (!named || shown < named)) toast.error(text);
      return false;
    } finally {
      this.busy = false;
    }
  }

  /** Focuses the first invalid control and returns how many there are. */
  async #focusFirst(): Promise<number> {
    await tick();
    const invalid = document.querySelectorAll<HTMLElement>("[aria-invalid=true]");
    invalid[0]?.focus();
    return invalid.length;
  }
}

export const required = (value: unknown, text = "This is required.") =>
  (typeof value === "string" ? value.trim() : value) ? undefined : text;
export const MIN_PASSWORD = 10;
export const passwordProblem = (value: string) =>
  value.length < MIN_PASSWORD ? `Use at least ${MIN_PASSWORD} characters.` : undefined;
export const emailProblem = (value: string) =>
  /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(value.trim())
    ? undefined
    : "Enter an email address such as name@example.com.";
