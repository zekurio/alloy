import { message, t } from "@alloy/i18n"
import { useNavigate } from "@solidjs/router"
import { Show } from "solid-js"

import { signUpWithPasskey } from "@/lib/auth-client"
import { toastAuthAttemptFailure } from "@/lib/auth-flow"
import { createForm } from "@/lib/form"
import { validateUsername } from "@/lib/form-validators"
import { reloadPublicConfig } from "@/lib/public-config"
import { Button } from "@/ui/components/button"
import { Field, FieldError, FieldLabel } from "@/ui/components/field"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/ui/components/input-group"
import { ArrowRightIcon, KeyRoundIcon, UserIcon } from "@/ui/icons"

interface PasskeySignUpFormProps {
  /**
   * Whether the new account goes on to the welcome dialog. The first admin,
   * made during setup, does not.
   */
  welcome?: boolean
  /** The token of the invite this sign-up goes through. */
  invite?: string
}

export function PasskeySignUpForm(props: PasskeySignUpFormProps) {
  const navigate = useNavigate()

  const form = createForm({
    defaultValues: { username: "" },
    validators: { username: { onChange: validateUsername } },
    onSubmit: async (values) => {
      try {
        await signUpWithPasskey({
          username: values.username.trim(),
          invite: props.invite,
        })
      } catch (cause) {
        toastAuthAttemptFailure(
          "passkey sign-up",
          message("Couldn't create your passkey account"),
          cause,
        )
        return
      }
      try {
        // The first account ends setup, and the root guard sends every page
        // to /setup until the config says so.
        await reloadPublicConfig()
        // The sign-up page sends a signed-in visitor home and the setup page
        // does once setup is done; this navigation comes after theirs and
        // wins. The next step shows the account's recovery key, then goes on
        // from there.
        navigate(
          props.welcome === false
            ? "/recovery-key"
            : "/recovery-key?welcome=true",
          { replace: true },
        )
      } catch (cause) {
        toastAuthAttemptFailure(
          "passkey sign-up",
          message("Couldn't finish passkey account setup"),
          cause,
        )
      }
    },
  })
  const invalid = () => (form.shownErrors("username")?.length ?? 0) > 0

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
            placeholder="alloy"
            value={form.values.username}
            onInput={(e) => form.setValue("username", e.currentTarget.value)}
            onBlur={() => form.blur("username")}
            aria-invalid={invalid() ? "true" : undefined}
            aria-describedby={invalid() ? "username-error" : undefined}
            aria-required="true"
            disabled={form.isSubmitting()}
          />
        </InputGroup>
        <FieldError id="username-error" errors={form.shownErrors("username")} />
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
          {t("Create account with passkey")}
          <ArrowRightIcon />
        </Show>
      </Button>
    </form>
  )
}
