import type { Page } from "./types";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    /** Messages per field path, e.g. `{ "url": "is not a valid URL" }`. */
    readonly fields: Record<string, string> = {},
    readonly retryAfter?: number,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

export type Query = Record<string, string | number | boolean | null | undefined>;

export function withQuery(path: string, query?: Query): string {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query ?? {})) {
    if (value !== undefined && value !== null && value !== "") params.set(key, String(value));
  }
  const text = params.toString();
  return text ? `${path}?${text}` : path;
}

let onUnauthenticated: () => void = () => {};
/** Called when a request finds that the session has ended. */
export function setUnauthenticatedHandler(handler: () => void) {
  onUnauthenticated = handler;
}

export interface RequestOptions {
  query?: Query;
  signal?: AbortSignal;
  /** Leaves a 401 to the caller instead of going to the sign-in page. */
  allow401?: boolean;
  /** `text` for HTML responses such as the status page preview. */
  as?: "json" | "text";
}

async function toError(response: Response): Promise<ApiError> {
  const body = await response.json().catch(() => null);
  const error = body?.error ?? {};
  const retry = Number(response.headers.get("retry-after")) || undefined;
  const fallback =
    response.status === 429
      ? `Too many requests. Try again ${retry ? `in ${retry} seconds` : "shortly"}.`
      : response.status >= 500
        ? "The server could not complete the request. Check the server log for details."
        : `The request failed with status ${response.status}.`;
  return new ApiError(
    response.status,
    error.code ?? "http_error",
    error.message ?? fallback,
    error.fields ?? {},
    retry,
  );
}

export async function request<T>(
  method: string,
  path: string,
  body?: unknown,
  options: RequestOptions = {},
): Promise<T> {
  const headers: Record<string, string> = {
    Accept: options.as === "text" ? "text/html" : "application/json",
  };
  if (method !== "GET") headers["X-Monitorly-Csrf"] = "1";
  let payload: BodyInit | undefined;
  if (body instanceof FormData) payload = body;
  else if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    payload = JSON.stringify(body);
  }
  let response: Response;
  try {
    response = await fetch(withQuery(`/api/v1${path}`, options.query), {
      method,
      headers,
      body: payload,
      signal: options.signal,
      credentials: "same-origin",
    });
  } catch (error) {
    if ((error as Error)?.name === "AbortError") throw error;
    throw new ApiError(0, "network", "The server cannot be reached. Check your connection and try again.");
  }
  if (!response.ok) {
    const error = await toError(response);
    if (response.status === 401 && !options.allow401) onUnauthenticated();
    throw error;
  }
  if (options.as === "text") return (await response.text()) as T;
  const text = response.status === 204 ? "" : await response.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

export const api = {
  get: <T>(path: string, query?: Query, options?: RequestOptions) =>
    request<T>("GET", path, undefined, { ...options, query }),
  post: <T = void>(path: string, body?: unknown, options?: RequestOptions) =>
    request<T>("POST", path, body, options),
  put: <T = void>(path: string, body?: unknown, options?: RequestOptions) =>
    request<T>("PUT", path, body, options),
  patch: <T = void>(path: string, body?: unknown, options?: RequestOptions) =>
    request<T>("PATCH", path, body, options),
  delete: <T = void>(path: string, options?: RequestOptions) =>
    request<T>("DELETE", path, undefined, options),
};

/** Follows cursors until the list ends. `max` bounds memory for very large installations. */
export async function all<T>(path: string, query?: Query, max = 2000): Promise<T[]> {
  const out: T[] = [];
  let cursor: string | null = null;
  do {
    const page: Page<T> = await api.get<Page<T>>(path, { limit: 200, ...query, cursor });
    out.push(...page.data);
    cursor = page.next_cursor;
  } while (cursor && out.length < max);
  return out;
}

export function isApiError(error: unknown, code?: string): error is ApiError {
  return error instanceof ApiError && (code === undefined || error.code === code);
}

/** Field messages of a validation error with the field's own wording, e.g. "Is not a valid URL". */
export function fieldErrors(error: unknown): Record<string, string> {
  if (!isApiError(error)) return {};
  return Object.fromEntries(
    Object.entries(error.fields).map(([field, text]) => [
      field,
      text.charAt(0).toUpperCase() + text.slice(1),
    ]),
  );
}
