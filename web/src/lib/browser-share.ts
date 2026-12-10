import { clientLogger } from "./client-log"
import { copyTextToClipboard } from "./clipboard"

type ShareResult = "shared" | "copied" | "cancelled" | "failed"

interface ShareUrlOptions {
  title?: string
  action?: string
}

/** True for the AbortError that fetch, XHR wrappers and AbortSignal raise. */
function isAbortError(cause: unknown): boolean {
  return (
    (cause instanceof DOMException || cause instanceof Error) &&
    cause.name === "AbortError"
  )
}

export async function shareUrlWithFallback(
  url: string,
  options: ShareUrlOptions = {},
): Promise<ShareResult> {
  const action = options.action ?? "share link"
  const share = globalThis.navigator?.share

  if (share) {
    try {
      await share.call(globalThis.navigator, {
        title: options.title,
        url,
      })
      return "shared"
    } catch (cause) {
      if (isAbortError(cause)) return "cancelled"
      clientLogger.warn(`[share] Failed to ${action}.`, cause)
    }
  }

  const copied = await copyTextToClipboard(url, { action })
  return copied ? "copied" : "failed"
}
