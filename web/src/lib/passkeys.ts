import { api } from "@/api/client"
import type {
  Passkey,
  WebAuthnAuthenticationOptions,
  WebAuthnRegistrationOptions,
  WebAuthnRegistrationVerifyRequest,
} from "@/api/schema.gen"

/**
 * The browser half of WebAuthn. The server sends the standard JSON form of
 * the options (`challengeId` + `options`) and takes the standard JSON form of
 * the credential back, so the browser's own `parse*FromJSON` and `toJSON` do
 * all the encoding; no WebAuthn library is needed.
 */

/** A credential in its JSON form, as the passkey verify operations take it. */
export type CredentialJson = WebAuthnRegistrationVerifyRequest["response"]

/** Runs a passkey registration ceremony for server-made creation options. */
export async function createPasskeyCredential(
  options: WebAuthnRegistrationOptions["options"],
): Promise<CredentialJson> {
  if (!isCreationOptions(options)) {
    throw new TypeError("The server sent invalid passkey options.")
  }
  const credential = await navigator.credentials.create({
    publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(options),
  })
  if (!(credential instanceof PublicKeyCredential)) {
    throw new DOMException("No passkey was created.", "NotAllowedError")
  }
  return { ...credential.toJSON() }
}

/** Runs a passkey sign-in ceremony for server-made request options. */
export async function getPasskeyAssertion(
  options: WebAuthnAuthenticationOptions["options"],
): Promise<CredentialJson> {
  if (!isRequestOptions(options)) {
    throw new TypeError("The server sent invalid passkey options.")
  }
  const credential = await navigator.credentials.get({
    publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(options),
  })
  if (!(credential instanceof PublicKeyCredential)) {
    throw new DOMException("No passkey was selected.", "NotAllowedError")
  }
  return { ...credential.toJSON() }
}

/**
 * The schema types the options as an open object; the browser's parser does
 * the real validation, so these only narrow to the JSON type it takes.
 */
function isCreationOptions(
  options: WebAuthnRegistrationOptions["options"],
): options is WebAuthnRegistrationOptions["options"] &
  PublicKeyCredentialCreationOptionsJSON {
  return typeof options.challenge === "string"
}

function isRequestOptions(
  options: WebAuthnAuthenticationOptions["options"],
): options is WebAuthnAuthenticationOptions["options"] &
  PublicKeyCredentialRequestOptionsJSON {
  return typeof options.challenge === "string"
}

/** Adds a passkey to the signed-in account, named by the user or not. */
export async function addPasskeyWithLabel(input: {
  label?: string | null
}): Promise<Passkey> {
  const start = await api.startMyPasskeyRegistration()
  const response = await createPasskeyCredential(start.options)
  const name = input.label?.trim()
  return api.createMyPasskey({
    body: { challengeId: start.challengeId, response, name: name || null },
  })
}
