import { isApiError, isNetworkError } from "@/api/client"
import { t } from "@/i18n"

/**
 * User-facing text for a failure, translated.
 *
 * - `ApiError`: the server's `message` is an English sentence that doubles as
 *   a catalog key, so `t()` localizes the known ones and passes the rest
 *   through unchanged.
 * - A request that never reached the server (`TypeError` from `fetch`): the
 *   catalog's "Failed to fetch" entry, which reads "the server is not
 *   reachable" in every locale, instead of the browser's own wording.
 * - Anything else with a message (a thrown `Error`, a string): that message.
 *
 * `fallback` is an English key for causes without usable text.
 */
export function errorMessage(
  cause: unknown,
  fallback = "Something went wrong",
): string {
  if (isNetworkError(cause)) return t("Failed to fetch")
  if (isApiError(cause)) return t(cause.message.trim() || fallback)
  const message = messageFromUnknown(cause)
  return t(message ?? fallback)
}

/** The trimmed message of an error-like value, or null. */
export function messageFromUnknown(cause: unknown): string | null {
  const raw =
    typeof cause === "string"
      ? cause
      : typeof cause === "object" && cause !== null && "message" in cause
        ? cause.message
        : null
  const message = typeof raw === "string" ? raw.trim() : ""
  return message ? message : null
}

/** True for the AbortError that fetch, XHR wrappers and AbortSignal raise. */
export function isAbortError(cause: unknown): boolean {
  return (
    (cause instanceof DOMException || cause instanceof Error) &&
    cause.name === "AbortError"
  )
}
