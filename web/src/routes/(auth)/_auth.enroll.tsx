import { useLocation } from "@solidjs/router"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/enroll#<token>`: the page behind a passkey link from an admin. An invite
 * makes a new account; a link for an account adds a passkey to it. The token
 * is the URL fragment, so it never reaches a proxy or access log. Legacy
 * resolves it with `resolvePasskeyLink` first and keeps what the page opened
 * with, so using the link up doesn't turn the page into "expired".
 */
export default function EnrollPage() {
  const location = useLocation()
  const token = () => location.hash.replace(/^#/, "")
  return <RoutePlaceholder route="enroll" values={[["token", token()]]} />
}
