import { SvelteMap } from "svelte/reactivity";

/**
 * Credentials that were created in this tab. The server shows them once, so they are kept in
 * memory only, long enough to show them on the next page.
 */
export const newCredentials = new SvelteMap<string, { token?: string; secret?: string; url?: string }>();
