import { api, ApiError, apiUrl, isApiError } from "@/api/client"
import type { CreateClipResponse } from "@/api/schema.gen"

/**
 * The source transfer of the v1 upload protocol (see `createClip` in
 * api/openapi.yaml): numbered parts with `uploadClipPart`, then
 * `completeClipUpload`. Ported from the legacy `@alloy/api` clip-upload.
 *
 * Parts go through `XMLHttpRequest` because `fetch` cannot report upload
 * progress portably; non-2xx answers become the same `ApiError` the typed
 * client throws.
 */

const UPLOAD_TIMEOUT_GRACE_MS = 30_000
const MIN_UPLOAD_TIMEOUT_MS = 30_000
// Each part and the completion request get this many tries on one ticket
// before the upload fails; transient errors back off 1s, then 2s.
const UPLOAD_REQUEST_ATTEMPTS = 3
const UPLOAD_RETRY_BASE_DELAY_MS = 1_000
// The spec allows parts in parallel. A few at once keeps the connection busy
// between parts without starving the rest of the page.
const PARALLEL_PARTS = 3

/** A network failure or timeout that never produced an HTTP response. */
class UploadTransportError extends Error {
  constructor(message: string) {
    super(message)
    this.name = "UploadTransportError"
  }
}

export function abortError(message = "Upload aborted"): DOMException {
  return new DOMException(message, "AbortError")
}

export function isAbortError(cause: unknown): boolean {
  return (
    (cause instanceof DOMException || cause instanceof Error) &&
    cause.name === "AbortError"
  )
}

export function throwIfAborted(
  signal: AbortSignal | undefined,
  message = "Upload aborted",
): void {
  if (signal?.aborted) throw abortError(message)
}

/**
 * Sends `body` as the created clip's source in numbered parts, then
 * completes it. A failed part is retried on the same ticket; any other
 * failure cancels the ticket (best effort) and rejects. The requests go to
 * the page's own origin and carry its session cookie, like every other
 * clip write.
 */
export async function uploadClipSource(
  { clipId, ticket }: CreateClipResponse,
  body: Blob,
  onProgress: (loaded: number, total: number) => void,
  signal?: AbortSignal,
): Promise<void> {
  const chunkSize = ticket.chunkSizeBytes
  const partCount = Math.max(1, Math.ceil(body.size / chunkSize))
  const expiresAtMs = Date.parse(ticket.expiresAt)
  // One part failing for good stops the others still in flight.
  const parts = new AbortController()
  const stopParts = () => parts.abort()
  signal?.addEventListener("abort", stopParts, { once: true })
  const loadedByPart = Array.from({ length: partCount }, () => 0)
  const report = () =>
    onProgress(
      loadedByPart.reduce((sum, loaded) => sum + loaded, 0),
      body.size,
    )

  let completed = false
  try {
    let next = 0
    const worker = async () => {
      while (next < partCount) {
        const index = next
        next += 1
        const start = index * chunkSize
        const end = Math.min(start + chunkSize, body.size)
        const chunk = body.slice(start, end)
        // Parts are addressed by number and the server replaces a part
        // atomically, so a failed part is re-sent on the same ticket.
        await withTransientRetry(() => {
          loadedByPart[index] = 0
          report()
          return uploadPart(
            apiUrl("uploadClipPart", {
              path: { clipId, partNumber: index + 1 },
            }),
            chunk,
            expiresAtMs,
            (loaded) => {
              loadedByPart[index] = loaded
              report()
            },
            parts.signal,
          )
        }, parts.signal)
        loadedByPart[index] = end - start
        report()
      }
    }
    const workers = Array.from(
      { length: Math.min(PARALLEL_PARTS, partCount) },
      () =>
        worker().catch((cause: unknown) => {
          stopParts()
          throw cause
        }),
    )
    const results = await Promise.allSettled(workers)
    throwIfAborted(signal)
    // Report the first real failure, not the aborts it caused in siblings.
    const failures = results.flatMap((result) =>
      result.status === "rejected" ? [result.reason] : [],
    )
    const failure =
      failures.find((cause) => !isAbortError(cause)) ?? failures[0]
    if (failures.length > 0) throw failure

    await withTransientRetry(
      () => api.completeClipUpload({ path: { clipId }, signal }),
      signal,
    )
    completed = true
    onProgress(body.size, body.size)
  } catch (cause) {
    // A completed ticket is used and answers 410; only an open one cancels.
    if (!completed) void cancelUploadTicket(clipId)
    throw cause
  } finally {
    signal?.removeEventListener("abort", stopParts)
  }
}

function uploadPart(
  url: string,
  body: Blob,
  expiresAtMs: number,
  onProgress: (loaded: number) => void,
  signal?: AbortSignal,
): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    const xhr = new XMLHttpRequest()
    let settled = false
    const abortRequest = () => xhr.abort()
    const settle = (fn: () => void) => {
      if (settled) return
      settled = true
      signal?.removeEventListener("abort", abortRequest)
      fn()
    }

    try {
      // Same origin, so the session cookie goes along without withCredentials.
      xhr.open("PUT", url)
      xhr.setRequestHeader("Content-Type", "application/octet-stream")
      xhr.setRequestHeader("Accept", "application/json")
    } catch (cause) {
      settle(() => reject(toError(cause, "Could not prepare upload request")))
      return
    }

    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable) onProgress(event.loaded)
    }
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        settle(resolve)
        return
      }
      settle(() => reject(apiErrorFromXhr(xhr)))
    }
    xhr.onerror = () =>
      settle(() =>
        reject(new UploadTransportError("Network error during upload")),
      )
    xhr.ontimeout = () =>
      settle(() => reject(new UploadTransportError("Upload timed out")))
    xhr.onabort = () => settle(() => reject(abortError()))
    if (signal) {
      if (signal.aborted) {
        settle(() => reject(abortError()))
        return
      }
      signal.addEventListener("abort", abortRequest, { once: true })
    }
    try {
      xhr.timeout = ticketTimeoutMs(expiresAtMs)
      xhr.send(body)
    } catch (cause) {
      settle(() => reject(toError(cause, "Could not start upload")))
    }
  })
}

/**
 * The `ApiError` for a non-2xx `XMLHttpRequest` answer, read the same way
 * the typed client reads a `fetch` response: the `{ error: { code, message,
 * details } }` envelope when there is one, else `http_<status>`.
 */
export function apiErrorFromXhr(xhr: XMLHttpRequest): ApiError {
  let code = `http_${xhr.status}`
  let message = xhr.statusText || `HTTP ${xhr.status}`
  let details: unknown
  try {
    const payload: unknown = JSON.parse(xhr.responseText)
    if (
      typeof payload === "object" &&
      payload !== null &&
      "error" in payload &&
      typeof payload.error === "object" &&
      payload.error !== null &&
      "code" in payload.error &&
      typeof payload.error.code === "string"
    ) {
      const error = payload.error
      code = payload.error.code
      if ("message" in error && typeof error.message === "string") {
        message = error.message || message
      }
      if ("details" in error) details = error.details
    }
  } catch {
    // A proxy or crash answered without the JSON envelope.
  }
  const retryAfter = Number(xhr.getResponseHeader("Retry-After"))
  return new ApiError(
    xhr.status,
    code,
    message,
    details,
    Number.isFinite(retryAfter) && retryAfter > 0 ? retryAfter : null,
  )
}

async function withTransientRetry<T>(
  run: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  for (let attempt = 1; ; attempt += 1) {
    throwIfAborted(signal)
    let delayMs = UPLOAD_RETRY_BASE_DELAY_MS * 2 ** (attempt - 1)
    try {
      return await run()
    } catch (cause) {
      if (attempt >= UPLOAD_REQUEST_ATTEMPTS || !isTransientUploadError(cause))
        throw cause
      // A rate limit says how long to wait; never retry sooner than that.
      if (isApiError(cause) && cause.retryAfterSec !== null) {
        delayMs = Math.max(delayMs, cause.retryAfterSec * 1000)
      }
    }
    await waitBeforeRetry(delayMs, signal)
  }
}

function isTransientUploadError(cause: unknown): boolean {
  if (cause instanceof UploadTransportError) return true
  // `fetch` (the completion request) rejects with a TypeError offline.
  if (cause instanceof TypeError) return true
  if (!(cause instanceof ApiError)) return false
  // 501 and 507 are permanent: the server lacks the feature or the disk.
  // 410 (ticket expired) and 413 can never succeed on this ticket either.
  if (cause.status === 501 || cause.status === 507) return false
  return cause.status === 408 || cause.status === 429 || cause.status >= 500
}

function waitBeforeRetry(delayMs: number, signal?: AbortSignal): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    const onAbort = () => {
      clearTimeout(timer)
      reject(abortError())
    }
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort)
      resolve()
    }, delayMs)
    signal?.addEventListener("abort", onAbort, { once: true })
  })
}

/** Until the ticket expires, plus a grace period. */
function ticketTimeoutMs(expiresAtMs: number): number {
  if (!Number.isFinite(expiresAtMs)) return 0
  return Math.max(
    MIN_UPLOAD_TIMEOUT_MS,
    expiresAtMs - Date.now() + UPLOAD_TIMEOUT_GRACE_MS,
  )
}

async function cancelUploadTicket(clipId: string): Promise<void> {
  try {
    await api.cancelClipUpload({ path: { clipId } })
  } catch {
    // Best effort: the caller fails or deletes the clip next, and the
    // server's expiry worker removes abandoned tickets anyway.
  }
}

function toError(cause: unknown, fallback: string): Error {
  return cause instanceof Error ? cause : new Error(fallback)
}
