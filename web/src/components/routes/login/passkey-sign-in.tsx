import { message, t } from "@alloy/i18n"
import { createSignal } from "solid-js"

import { isApiError } from "@/api/client"
import { signInWithPasskey } from "@/lib/auth-client"
import { toastAuthAttemptFailure } from "@/lib/auth-flow"
import { AUTH_ERROR_CODES } from "@/lib/contracts"
import { Button } from "@/ui/components/button"
import { KeyRoundIcon } from "@/ui/icons"

/**
 * Discoverable-credential sign-in. Once the session is stored the login
 * page's guard moves on, honoring `?redirect=`; on the OAuth link page,
 * whose guard lets a signed-in visitor stay, the page switches to the link
 * step instead.
 */
export function PasskeySignIn(props: { onReactivationRequired?: () => void }) {
  const [pending, setPending] = createSignal(false)

  async function signIn() {
    if (pending()) return
    setPending(true)
    try {
      await signInWithPasskey()
      // Stays pending: the page is on its way out.
    } catch (cause) {
      setPending(false)
      if (
        isApiError(cause, AUTH_ERROR_CODES.accountReactivationRequired) &&
        props.onReactivationRequired
      ) {
        props.onReactivationRequired()
        return
      }
      toastAuthAttemptFailure(
        "passkey sign-in",
        message("Passkey sign-in failed"),
        cause,
      )
    }
  }

  return (
    <Button
      type="button"
      variant="secondary"
      size="lg"
      class="w-full gap-3"
      disabled={pending()}
      onClick={() => void signIn()}
    >
      <KeyRoundIcon class="size-4" />
      <span class="truncate">
        {pending()
          ? t("Waiting for authenticator…")
          : t("Continue with a passkey")}
      </span>
    </Button>
  )
}
