import type { PublicAuthConfig } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Link } from "@tanstack/react-router"
import { type ReactNode, useEffect, useState } from "react"

import { SignInReactivationPrompt } from "@/components/account/reactivate-account-prompt"
import { canSignUp } from "@/lib/auth-access"
import { authClient } from "@/lib/auth-client"
import { useSignedOut } from "@/lib/auth-hooks"
import { passkeysSupported } from "@/lib/passkey-support"

import { OAuthSignIn } from "./oauth-sign-in"
import { PasskeySignIn } from "./passkey-sign-in"

type LoginPageInnerProps = {
  config: PublicAuthConfig
  redirectTo?: string
  reactivate?: boolean
}

/**
 * Presentational sign-in card body. Renders the configured sign-in methods.
 * Shared by the real login page and the admin login-appearance preview, so it
 * must stay free of redirect/navigation side effects.
 */
export function LoginForm({
  config,
  passkeySupported,
  redirectTo,
  onReactivationRequired,
  notice,
  footer,
}: {
  config: PublicAuthConfig
  passkeySupported: boolean
  redirectTo?: string
  onReactivationRequired?: () => void
  /** Shown between the heading and the sign-in methods. */
  notice?: ReactNode
  /** Replaces the sign-up prompt below the sign-in methods. */
  footer?: ReactNode
}) {
  const { oidc, passkeyEnabled } = config
  const showPasskeySignIn = passkeyEnabled && passkeySupported

  return (
    <>
      <div className="mb-8 space-y-1.5">
        <h2 className="text-foreground text-2xl font-semibold tracking-[-0.02em]">
          {t("Sign in")}
        </h2>
      </div>

      {notice}

      <div className="flex flex-col gap-3">
        {showPasskeySignIn ? (
          <PasskeySignIn
            redirectTo={redirectTo}
            onReactivationRequired={onReactivationRequired}
          />
        ) : null}
        {oidc ? <OAuthSignIn provider={oidc} redirectTo={redirectTo} /> : null}
      </div>

      {showPasskeySignIn ? (
        <p className="mt-3 text-center text-sm">
          <Link
            to="/recover"
            className="text-foreground-muted hover:text-foreground underline-offset-4 hover:underline"
          >
            {t("Lost your passkey?")}
          </Link>
        </p>
      ) : null}

      {passkeyEnabled && !passkeySupported ? (
        <p className="text-foreground-muted mt-4 text-sm">
          {t(
            "Passkey sign-in is enabled, but this browser does not support passkeys.",
          )}
        </p>
      ) : null}

      {footer !== undefined ? (
        footer
      ) : canSignUp(config) ? (
        <p className="text-foreground-muted mt-6 text-center text-sm">
          {t("Don't have an account?")}{" "}
          <Link
            to="/sign-up"
            className="text-foreground hover:text-accent font-medium underline-offset-4 hover:underline"
          >
            {t("Create one")}
          </Link>
        </p>
      ) : null}
    </>
  )
}

export function LoginPageInner({
  config,
  redirectTo,
  reactivate = false,
}: LoginPageInnerProps) {
  const canRender = useSignedOut()
  const [reactivationRequired, setReactivationRequired] = useState(reactivate)
  const passkeySupported = passkeysSupported()

  useEffect(() => {
    if (config.passkeyEnabled && passkeySupported) {
      authClient.signIn.preloadPasskey()
    }
  }, [config.passkeyEnabled, passkeySupported])

  if (!canRender) return null

  return (
    <>
      <LoginForm
        config={config}
        passkeySupported={passkeySupported}
        redirectTo={redirectTo}
        onReactivationRequired={() => setReactivationRequired(true)}
      />
      <SignInReactivationPrompt
        open={reactivationRequired}
        redirectTo={redirectTo}
        onDismiss={() => setReactivationRequired(false)}
      />
    </>
  )
}
