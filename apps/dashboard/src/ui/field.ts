import { getContext, setContext } from "svelte";

export interface FieldContext {
  readonly id: string;
  readonly describedBy: string | undefined;
  readonly invalid: boolean;
  readonly required: boolean;
}

const KEY = Symbol("field");

export const setField = (context: FieldContext) => setContext(KEY, context);
/** Lets controls inside `<Field>` pick up the label association, help and error text. */
export const getField = () => getContext<FieldContext | undefined>(KEY);
