import type { PublicAuthConfig } from "@alloy/api"
import { t } from "@alloy/i18n"
import { useQuery } from "@tanstack/react-query"

import { LoadErrorCallout } from "@/components/routes/load-error"
import {
  LinkedAccountsCard,
  shouldShowLinkedAccountsCard,
} from "@/components/routes/settings/linked-accounts-card"
import { PasskeysCard } from "@/components/routes/settings/passkeys-card"
import { RecoveryKeyCard } from "@/components/routes/settings/recovery-key-card"
import {
  linkedAccountsQueryOptions,
  passkeysQueryOptions,
} from "@/lib/auth-query-keys"
import { errorMessage } from "@/lib/error-message"
import { useSuspenseAuthConfig } from "@/lib/session-suspense"

function useSecurityData(config: PublicAuthConfig) {
  const accountsQuery = useQuery(linkedAccountsQueryOptions())

  const passkeysQuery = useQuery({
    ...passkeysQueryOptions(),
    enabled: config.passkeyEnabled,
  })

  return {
    accounts: accountsQuery.data ?? null,
    passkeys: config.passkeyEnabled ? (passkeysQuery.data ?? null) : null,
    loading:
      accountsQuery.isPending ||
      (config.passkeyEnabled && passkeysQuery.isPending),
    error: accountsQuery.error
      ? errorMessage(accountsQuery.error, t("Couldn't load accounts"))
      : config.passkeyEnabled && passkeysQuery.error
        ? errorMessage(passkeysQuery.error, t("Couldn't load passkeys"))
        : null,
    retry: async () => {
      // refetch() ignores `enabled`, so skip passkeys when they are off.
      await Promise.all([
        accountsQuery.refetch(),
        config.passkeyEnabled ? passkeysQuery.refetch() : null,
      ])
    },
    refreshAccounts: async () => {
      await accountsQuery.refetch()
    },
    refreshPasskeys: async () => {
      await passkeysQuery.refetch()
    },
  }
}

export function SecuritySettings() {
  const config = useSuspenseAuthConfig()
  const security = useSecurityData(config)

  if (security.loading) return null

  if (!security.accounts) {
    return (
      <LoadErrorCallout
        message={security.error}
        onRetry={() => void security.retry()}
      />
    )
  }

  const showLinkedAccounts = shouldShowLinkedAccountsCard(
    config,
    security.accounts,
  )
  const showPasskeys = config.passkeyEnabled && security.passkeys !== null

  return (
    <>
      {/* A failed passkey load hides the card, so offer the retry here. */}
      {security.error ? (
        <LoadErrorCallout
          message={security.error}
          onRetry={() => void security.retry()}
        />
      ) : null}
      {showPasskeys && (
        <PasskeysCard
          passkeys={security.passkeys ?? []}
          onRefresh={security.refreshPasskeys}
        />
      )}
      {/* Loads on its own and shows its own load error. */}
      {config.passkeyEnabled && <RecoveryKeyCard />}
      {showLinkedAccounts && (
        <LinkedAccountsCard
          accounts={security.accounts}
          config={config}
          hasPasskeySignIn={
            config.passkeyEnabled && (security.passkeys?.length ?? 0) > 0
          }
          onRefresh={security.refreshAccounts}
        />
      )}
    </>
  )
}
