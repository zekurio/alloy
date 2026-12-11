import { isApiError } from "@/api/client"

const MAX_ATTEMPTS = 4
const MAX_WAIT_MS = 15_000

/**
 * Runs a request again when the server answers `429 rate_limited` with a
 * `Retry-After`. Image uploads (avatar, banner, screenshot, game artwork)
 * get that answer while the server's image workers and their queue are
 * full (api/README.md): the image is fine, the server is busy. After the
 * last attempt the 429 is thrown like any other failure.
 */
export async function retryRateLimited<Result>(
  request: () => Promise<Result>,
): Promise<Result> {
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await request()
    } catch (cause) {
      if (
        attempt >= MAX_ATTEMPTS ||
        !isApiError(cause, "rate_limited") ||
        cause.retryAfterSec === null
      ) {
        throw cause
      }
      const waitMs = Math.min(cause.retryAfterSec * 1000, MAX_WAIT_MS)
      await new Promise((resolve) => setTimeout(resolve, waitMs))
    }
  }
}
