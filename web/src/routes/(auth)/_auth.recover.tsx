import { message, t } from "@alloy/i18n"
import { useNavigate } from "@solidjs/router"
import { createSignal, onSettled, Show } from "solid-js"

import { isApiError } from "@/api/client"
import type { AccountRecovery } from "@/api/schema.gen"
import { AuthStep } from "@/components/auth/auth-step"
import { SignInReactivationPrompt } from "@/components/auth/reactivate-account-prompt"
import { RecoveryKeyDisplay } from "@/components/auth/recovery-key-display"
import { recoverAccount } from "@/lib/auth-client"
import { toastAuthAttemptFailure } from "@/lib/auth-flow"
import { setShowingRecoveredKey } from "@/lib/auth-guards"
import { AUTH_ERROR_CODES } from "@/lib/contracts"
import { createForm } from "@/lib/form"
import { passkeysSupported } from "@/lib/passkey-support"
import { Button } from "@/ui/components/button"
import { Field, FieldError, FieldLabel } from "@/ui/components/field"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/ui/components/input-group"
import {
  ArrowRightIcon,
  KeyRoundIcon,
  KeySquareIcon,
  UserIcon,
} from "@/ui/icons"

/**
 * `/recover` (guards: signed-out unless showing a recovered key, passkeys
 * on): the way back in after losing every passkey. A username and the
 * account's recovery key create a new passkey and sign in. The key is used
 * up, so the page shows its replacement.
 */
export default function RecoverPage() {
  const navigate = useNavigate()
  const [recovery, setRecovery] = createSignal<AccountRecovery | null>(null)
  const [reactivationRequired, setReactivationRequired] = createSignal(false)

  // Leaving the page by any way drops the flag, so the guard works again.
  onSettled(() => () => setShowingRecoveredKey(false))

  return (
    <Show
      when={recovery()}
      fallback={
        <Show
          when={passkeysSupported()}
          fallback={
            <AuthStep
              title={t("This browser does not support passkeys.")}
              description={t(
                "Getting back in creates a new passkey. Open this page in a browser that supports them.",
              )}
            >
              <BackToSignIn />
            </AuthStep>
          }
        >
          <AuthStep
            title={t("Get back into your account")}
            description={t(
              "Enter your username and recovery key. You'll create a new passkey and be signed in.",
            )}
          >
            <RecoverForm
              onRecovered={setRecovery}
              onReactivationRequired={() => setReactivationRequired(true)}
            />
            <BackToSignIn />
            <SignInReactivationPrompt
              open={reactivationRequired()}
              onDismiss={() => setReactivationRequired(false)}
            />
          </AuthStep>
        </Show>
      }
    >
      {(result) => (
        <AuthStep
          title={t("Save your new recovery key")}
          description={t(
            "You're signed in with a new passkey. Your old recovery key no longer works.",
          )}
        >
          <div class="flex flex-col gap-6">
            <RecoveryKeyDisplay
              recoveryKey={result().recoveryKey}
              username={result().session.user.username}
            />
            <Button
              type="button"
              variant="primary"
              size="lg"
              class="w-full"
              onClick={() => {
                // Leave first, then let the guard work again.
                navigate("/", { replace: true })
                setShowingRecoveredKey(false)
              }}
            >
              {t("I've saved it")}
              <ArrowRightIcon />
            </Button>
          </div>
        </AuthStep>
      )}
    </Show>
  )
}

function RecoverForm(props: {
  onRecovered: (recovery: AccountRecovery) => void
  onReactivationRequired: () => void
}) {
  const form = createForm({
    defaultValues: { username: "", recoveryKey: "" },
    validators: {
      username: {
        onChange: (value) =>
          value.trim() ? undefined : t("Username can't be empty"),
      },
      recoveryKey: {
        onChange: (value) =>
          value.trim() ? undefined : t("Enter your recovery key"),
      },
    },
    onSubmit: async (values) => {
      // The recovery signs in before it returns the new key; keep the page
      // up through that.
      setShowingRecoveredKey(true)
      try {
        // The server ignores case, spaces and hyphens in the key.
        const result = await recoverAccount({
          username: values.username.trim(),
          recoveryKey: values.recoveryKey.trim(),
        })
        props.onRecovered(result)
      } catch (cause) {
        setShowingRecoveredKey(false)
        if (isApiError(cause, AUTH_ERROR_CODES.accountReactivationRequired)) {
          props.onReactivationRequired()
          return
        }
        toastAuthAttemptFailure(
          "account recovery",
          message("Account recovery failed"),
          cause,
        )
      }
    },
  })
  const invalid = (name: "username" | "recoveryKey") =>
    (form.shownErrors(name)?.length ?? 0) > 0

  return (
    <form onSubmit={form.handleSubmit} class="flex flex-col gap-5">
      <Field>
        <FieldLabel for="username" required>
          {t("Username")}
        </FieldLabel>
        <InputGroup>
          <InputGroupAddon>
            <UserIcon />
          </InputGroupAddon>
          <InputGroupInput
            id="username"
            type="text"
            autocapitalize="none"
            autocomplete="username"
            autocorrect="off"
            spellcheck={false}
            value={form.values.username}
            onInput={(e) => form.setValue("username", e.currentTarget.value)}
            onBlur={() => form.blur("username")}
            aria-invalid={invalid("username") ? "true" : undefined}
            aria-describedby={
              invalid("username") ? "username-error" : undefined
            }
            aria-required="true"
            disabled={form.isSubmitting()}
          />
        </InputGroup>
        <FieldError id="username-error" errors={form.shownErrors("username")} />
      </Field>

      <Field>
        <FieldLabel for="recoveryKey" required>
          {t("Recovery key")}
        </FieldLabel>
        <InputGroup>
          <InputGroupAddon>
            <KeySquareIcon />
          </InputGroupAddon>
          <InputGroupInput
            id="recoveryKey"
            type="text"
            autocapitalize="none"
            autocomplete="off"
            autocorrect="off"
            spellcheck={false}
            placeholder="XXXX-XXXX-XXXX-XXXX-…"
            class="font-mono"
            value={form.values.recoveryKey}
            onInput={(e) => form.setValue("recoveryKey", e.currentTarget.value)}
            onBlur={() => form.blur("recoveryKey")}
            aria-invalid={invalid("recoveryKey") ? "true" : undefined}
            aria-describedby={
              invalid("recoveryKey") ? "recoveryKey-error" : undefined
            }
            aria-required="true"
            disabled={form.isSubmitting()}
          />
        </InputGroup>
        <FieldError
          id="recoveryKey-error"
          errors={form.shownErrors("recoveryKey")}
        />
      </Field>

      <Button
        type="submit"
        variant="primary"
        size="lg"
        class="w-full"
        disabled={!form.canSubmit()}
      >
        <Show
          when={!form.isSubmitting()}
          fallback={t("Waiting for authenticator…")}
        >
          <KeyRoundIcon class="size-4" />
          {t("Create passkey and sign in")}
        </Show>
      </Button>
    </form>
  )
}

function BackToSignIn() {
  return (
    <p class="text-foreground-muted mt-6 text-sm">
      <a
        href="/login"
        class="text-foreground hover:text-accent font-medium underline-offset-4 hover:underline"
      >
        {t("Back to sign in")}
      </a>
    </p>
  )
}
