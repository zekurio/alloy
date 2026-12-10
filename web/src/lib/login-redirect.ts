/**
 * Sanitize a `?redirect=` target for the login page. Only same-origin absolute
 * paths are allowed: protocol-relative (`//host`) and backslash variants are
 * rejected so the value can never send the user to another origin.
 */
export function sanitizeLoginRedirect(cause: unknown): string | null {
  if (typeof cause !== "string" || cause.length === 0) return null
  if (!cause.startsWith("/")) return null
  if (cause.startsWith("//") || cause.startsWith("/\\")) return null
  return cause
}
