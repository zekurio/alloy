import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/recover` (guards: `redirectSignedIn`, passkeys on): a username and the
 * account's recovery key create a new passkey and sign in
 * (`recoverAccount` in `@/lib/auth-client`); the page then shows the new key.
 * Legacy keeps the page up while it shows that key although the visitor is
 * now signed in; see the note on `redirectSignedIn` in router.tsx.
 */
export default function RecoverPage() {
  return <RoutePlaceholder route="recover" />
}
