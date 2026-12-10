/**
 * Whether this browser can create and use passkeys. Besides WebAuthn itself
 * the app needs the browser's JSON helpers for it (`passkeys.ts`), which every
 * current browser ships; older ones are treated as passkey-less.
 */
export function passkeysSupported(): boolean {
  const credential = window.PublicKeyCredential
  return (
    typeof credential === "function" &&
    typeof credential.parseCreationOptionsFromJSON === "function" &&
    typeof credential.parseRequestOptionsFromJSON === "function"
  )
}
