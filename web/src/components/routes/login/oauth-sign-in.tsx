import { message, t } from "@alloy/i18n"
import { createSignal } from "solid-js"

import type { PublicOidcConfig } from "@/api/schema.gen"
import { OAuthButton } from "@/components/auth/oauth-button"
import { startOAuthSignIn } from "@/lib/auth-client"
import { authCallbackUrl, toastAuthAttemptFailure } from "@/lib/auth-flow"

export function OAuthSignIn(props: {
  provider: PublicOidcConfig
  /** Same-origin return target after sign-in. */
  redirectTo?: string
}) {
  // Stays true once the browser is on its way to the provider.
  const [pending, setPending] = createSignal(false)

  async function signIn() {
    if (pending()) return
    setPending(true)
    try {
      await startOAuthSignIn(authCallbackUrl(props.redirectTo ?? "/"))
    } catch (cause) {
      setPending(false)
      toastAuthAttemptFailure(
        "OAuth sign-in",
        message("OAuth sign-in failed"),
        cause,
      )
    }
  }

  return (
    <OAuthButton
      displayName={props.provider.displayName}
      pendingLabel={pending() ? t("Redirecting…") : undefined}
      class="w-full"
      disabled={pending()}
      onClick={() => void signIn()}
    />
  )
}
