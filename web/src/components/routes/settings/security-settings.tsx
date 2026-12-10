import { t } from "@alloy/i18n"
import { query, revalidate } from "@solidjs/router"
import { createMemo, createSignal, Errored, Loading, Show } from "solid-js"

import { api } from "@/api/client"
import type { LinkedAccount, Passkey } from "@/api/schema.gen"
import { LoadErrorCallout } from "@/components/routes/load-error"
import {
  LinkedAccountsCard,
  shouldShowLinkedAccountsCard,
} from "@/components/routes/settings/linked-accounts-card"
import {
  PasskeysCard,
  type ApplyPasskeyWrite,
} from "@/components/routes/settings/passkeys-card"
import { RecoveryKeyCard } from "@/components/routes/settings/recovery-key-card"
import { errorMessage } from "@/lib/error-message"
import { publicConfig } from "@/lib/public-config"

const getMyLinkedAccounts = query(
  async () => (await api.listMyLinkedAccounts()).items,
  "myLinkedAccounts",
)

const getMyPasskeys = query(
  async () => (await api.listMyPasskeys()).items,
  "myPasskeys",
)

/**
 * The passkey list, or why there is none: passkeys are off on this server,
 * or the list failed to load (which leaves the other cards in place).
 */
type PasskeyState =
  | { kind: "off" }
  | { kind: "loaded"; items: Passkey[] }
  | { kind: "failed"; error: unknown }

/** Refetches every security read, skipping passkeys while they are off. */
function retrySecurity() {
  revalidate(
    publicConfig().passkeyEnabled
      ? [getMyLinkedAccounts.key, getMyPasskeys.key]
      : getMyLinkedAccounts.key,
  )
}

export function SecuritySettings() {
  return (
    <Errored fallback={securityLoadError}>
      <Loading fallback={null}>
        <SecurityCards />
      </Loading>
    </Errored>
  )
}

function SecurityCards() {
  // Each list is the server's answer, replaced by a write's result until the
  // background refetch lands.
  const [accounts, setAccounts] = createSignal<LinkedAccount[]>(() =>
    getMyLinkedAccounts(),
  )
  const [passkeyState, setPasskeyState] = createSignal<PasskeyState>(
    async (): Promise<PasskeyState> => {
      if (!publicConfig().passkeyEnabled) return { kind: "off" }
      try {
        return { kind: "loaded", items: await getMyPasskeys() }
      } catch (error) {
        return { kind: "failed", error }
      }
    },
  )

  const passkeys = createMemo(() => {
    const state = passkeyState()
    return state.kind === "loaded" ? state.items : null
  })
  const passkeyError = createMemo(() => {
    const state = passkeyState()
    return state.kind === "failed"
      ? errorMessage(state.error, t("Couldn't load passkeys"))
      : null
  })

  const applyPasskeyWrite: ApplyPasskeyWrite = (update) => {
    setPasskeyState((state) =>
      state.kind === "loaded"
        ? { kind: "loaded", items: update(state.items) }
        : state,
    )
    revalidate(getMyPasskeys.key)
  }

  return (
    <>
      {/* A failed passkey load hides the card, so offer the retry here. */}
      <Show when={passkeyError()}>
        {(message) => (
          <LoadErrorCallout message={message()} onRetry={retrySecurity} />
        )}
      </Show>
      <Show when={passkeys()}>
        {(list) => (
          <PasskeysCard passkeys={list()} applyWrite={applyPasskeyWrite} />
        )}
      </Show>
      {/* Loads on its own and shows its own load error. */}
      <Show when={publicConfig().passkeyEnabled}>
        <RecoveryKeyCard />
      </Show>
      <Show when={shouldShowLinkedAccountsCard(publicConfig(), accounts())}>
        <LinkedAccountsCard
          accounts={accounts()}
          config={publicConfig()}
          hasPasskeySignIn={(passkeys()?.length ?? 0) > 0}
          onRefresh={() => revalidate(getMyLinkedAccounts.key)}
          onUnlinked={(account) =>
            setAccounts((current) =>
              current.filter((entry) => entry.id !== account.id),
            )
          }
        />
      </Show>
    </>
  )
}

/** The load failure, with a retry that refetches before re-rendering. */
function securityLoadError(error: () => unknown, reset: () => void) {
  return (
    <LoadErrorCallout
      message={errorMessage(error(), t("Couldn't load accounts"))}
      onRetry={() => {
        retrySecurity()
        reset()
      }}
    />
  )
}
