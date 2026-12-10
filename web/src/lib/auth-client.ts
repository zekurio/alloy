import { api } from "@/api/client"
import type {
  AccountRecovery,
  Session,
  StartPasskeySignUpRequest,
} from "@/api/schema.gen"

import { createPasskeyCredential, getPasskeyAssertion } from "./passkeys"
import { setSession } from "./session"

/**
 * Sign-in ceremonies against the v1 auth API. Each one that ends signed in
 * stores the session it answered (`setSession`), which re-runs the route
 * guards; callers navigate afterwards (see `completeAuthSessionFlow`).
 * Failures reject with the `ApiError` or the browser's WebAuthn error
 * (`NotAllowedError` when the person cancels); `toastAuthAttemptFailure` in
 * `auth-flow.ts` turns either into a toast.
 *
 * Reads and other account writes are plain `api.<operationId>` calls.
 */

export async function signInWithPasskey(): Promise<Session> {
  const start = await api.startPasskeySignIn()
  const response = await getPasskeyAssertion(start.options)
  const session = await api.finishPasskeySignIn({
    body: { challengeId: start.challengeId, response },
  })
  setSession(session)
  return session
}

export async function signUpWithPasskey(input: {
  username: string
  /** The token of the invite this sign-up goes through. */
  invite?: string
}): Promise<Session> {
  const body: StartPasskeySignUpRequest = {
    username: input.username,
  }
  if (input.invite) body.invite = input.invite
  const start = await api.startPasskeySignUp({ body })
  const response = await createPasskeyCredential(start.options)
  const session = await api.finishPasskeySignUp({
    body: { challengeId: start.challengeId, response },
  })
  setSession(session)
  return session
}

/** Uses an admin's passkey link: adds a passkey to its account and signs in. */
export async function enrollPasskey(token: string): Promise<Session> {
  const start = await api.startPasskeyEnroll({ body: { token } })
  const response = await createPasskeyCredential(start.options)
  const session = await api.finishPasskeyEnroll({
    body: { challengeId: start.challengeId, response },
  })
  setSession(session)
  return session
}

/** A username and recovery key make a new passkey and sign in. */
export async function recoverAccount(input: {
  username: string
  recoveryKey: string
}): Promise<AccountRecovery> {
  const start = await api.startAccountRecovery({ body: input })
  const response = await createPasskeyCredential(start.options)
  const recovery = await api.finishAccountRecovery({
    body: { challengeId: start.challengeId, response },
  })
  setSession(recovery.session)
  return recovery
}

/** Reactivates a self-disabled account after a sign-in asked for it. */
export async function reactivateAccount(): Promise<Session> {
  const session = await api.reactivateAccount()
  setSession(session)
  return session
}

/**
 * Starts an OIDC sign-in: the server answers with the provider's URL and the
 * browser leaves for it. `callbackURL` is the in-app path to land on after.
 */
export async function startOAuthSignIn(callbackURL?: string): Promise<void> {
  const { url } = await api.startOAuthSignIn({
    body: { callbackURL: callbackURL ?? null },
  })
  window.location.assign(url)
}
