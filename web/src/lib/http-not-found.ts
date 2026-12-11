import { isApiError } from "@/api/client"

/** The API answered 404: the resource doesn't exist, so retrying can't help. */
export function isHttpNotFound(cause: unknown): boolean {
  return isApiError(cause) && cause.status === 404
}
