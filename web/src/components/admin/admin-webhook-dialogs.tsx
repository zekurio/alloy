import { t } from "@alloy/i18n"
import { revalidate } from "@solidjs/router"
import type { ComponentProps, JSX } from "@solidjs/web"
import { action, createOptimistic, createSignal, For, Show } from "solid-js"

import { api } from "@/api/client"
import type {
  CreateAdminWebhookRequest,
  UpdateAdminWebhookRequest,
  WebhookProvider,
} from "@/api/schema.gen"
import { WEBHOOK_PROVIDERS } from "@/lib/contracts"
import { errorMessage } from "@/lib/error-message"
import { createForm, type Form } from "@/lib/form"
import { Button } from "@/ui/components/button"
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@/ui/components/field"
import { Input } from "@/ui/components/input"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
  ResponsiveDialogTrigger,
} from "@/ui/components/responsive-dialog"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/ui/components/select"
import { PlusIcon } from "@/ui/icons"

import { AdminDialogFooter } from "./admin-dialog-footer"
import {
  getAdminWebhooks,
  WEBHOOK_PROVIDER_LABELS,
  WEBHOOK_URL_PLACEHOLDERS,
  type AdminWebhookRow,
} from "./admin-webhook-data"

type CreateWebhookValues = {
  name: string
  provider: WebhookProvider
  url: string
  secret: string
}

const NEW_WEBHOOK: CreateWebhookValues = {
  name: "",
  provider: "discord",
  url: "",
  secret: "",
}

type EditWebhookValues = {
  name: string
  url: string
  secret: string
}

function isWebhookProvider(value: unknown): value is WebhookProvider {
  return value === "discord" || value === "fluxer" || value === "generic"
}

/**
 * Wraps a webhook write in an action that refetches the list before it
 * settles. The action holds the form's settled state through that refetch, so
 * the optimistic `saving` flag keeps the footer in its pending state until the
 * transition lands.
 */
function createWebhookSave<Args extends unknown[]>(
  write: (...args: Args) => Promise<unknown>,
) {
  const [saving, setSaving] = createOptimistic(false)
  const save = action(async function* (...args: Args) {
    setSaving(true)
    await write(...args)
    yield
    revalidate(getAdminWebhooks.key)
  })
  return { saving, save }
}

export function CreateWebhookDialog() {
  const [open, setOpen] = createSignal(false)

  return (
    <WebhookDialog
      open={open()}
      onOpenChange={setOpen}
      renderTrigger={(triggerProps) => (
        <Button {...triggerProps} type="button" variant="secondary">
          <PlusIcon />
          {t("Add webhook")}
        </Button>
      )}
      title={t("New webhook")}
      description={t(
        "Public clips are announced here as soon as they finish encoding.",
      )}
    >
      <CreateWebhookForm onSaved={() => setOpen(false)} />
    </WebhookDialog>
  )
}

/** Lives inside the dialog content, so closing the dialog discards the draft. */
function CreateWebhookForm(props: { onSaved: () => void }) {
  const create = createWebhookSave((body: CreateAdminWebhookRequest) =>
    api.createAdminWebhook({ body }),
  )
  const form = createForm<CreateWebhookValues>({
    defaultValues: NEW_WEBHOOK,
    onSubmit: async (values) => {
      const body: CreateAdminWebhookRequest = {
        name: values.name.trim(),
        provider: values.provider,
        url: values.url.trim(),
      }
      if (values.provider === "generic" && values.secret) {
        body.secret = values.secret
      }
      await create.save(body)
      props.onSaved()
    },
  })
  const provider = () => form.values.provider

  return (
    <WebhookForm
      form={form}
      saving={create.saving()}
      fallbackError={t("Couldn't create webhook")}
    >
      <WebhookNameField
        id="new-webhook-name"
        value={form.values.name}
        onValueChange={(value) => form.setValue("name", value)}
        placeholder={t("e.g. #clips")}
      />
      <Field>
        <FieldLabel for="new-webhook-provider">{t("Provider")}</FieldLabel>
        <Select
          value={provider()}
          onValueChange={(value) => {
            if (isWebhookProvider(value)) form.setValue("provider", value)
          }}
        >
          <SelectTrigger id="new-webhook-provider" size="sm">
            <SelectValue>{WEBHOOK_PROVIDER_LABELS[provider()]}</SelectValue>
          </SelectTrigger>
          <SelectContent>
            <For each={WEBHOOK_PROVIDERS}>
              {(option) => (
                <SelectItem value={option}>
                  {WEBHOOK_PROVIDER_LABELS[option]}
                </SelectItem>
              )}
            </For>
          </SelectContent>
        </Select>
        <FieldDescription>
          {provider() === "generic"
            ? t("Your endpoint receives a signed JSON payload.")
            : t("{provider} renders the clip link as a playable preview.", {
                provider: WEBHOOK_PROVIDER_LABELS[provider()],
              })}
        </FieldDescription>
      </Field>
      <Field>
        <FieldLabel for="new-webhook-url">{t("Endpoint URL")}</FieldLabel>
        <Input
          id="new-webhook-url"
          value={form.values.url}
          onInput={(event) => form.setValue("url", event.currentTarget.value)}
          placeholder={WEBHOOK_URL_PLACEHOLDERS[provider()]}
          type="url"
          required
        />
      </Field>
      <Show when={provider() === "generic"}>
        <WebhookSecretField
          id="new-webhook-secret"
          value={form.values.secret}
          onValueChange={(value) => form.setValue("secret", value)}
          description={t(
            "Used to sign each payload so your endpoint can verify it.",
          )}
        />
      </Show>
    </WebhookForm>
  )
}

export function EditWebhookDialog(props: {
  webhook: AdminWebhookRow
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  return (
    <WebhookDialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title={t("Edit webhook")}
      description={
        <>
          {WEBHOOK_PROVIDER_LABELS[props.webhook.provider]} ·{" "}
          {props.webhook.url}
        </>
      }
    >
      {/* A saved name reseeds the draft. */}
      <Show when={props.webhook.name} keyed>
        {(name) => (
          <EditWebhookForm
            initialName={name}
            webhook={props.webhook}
            onSaved={() => props.onOpenChange(false)}
          />
        )}
      </Show>
    </WebhookDialog>
  )
}

function EditWebhookForm(props: {
  /** The stored name the draft starts from; fixed for this form. */
  initialName: string
  webhook: AdminWebhookRow
  onSaved: () => void
}) {
  const update = createWebhookSave(
    (webhookId: string, body: UpdateAdminWebhookRequest) =>
      api.updateAdminWebhook({ path: { webhookId }, body }),
  )
  const form = createForm<EditWebhookValues>({
    // URL and secret start blank: the stored URL may be masked and the
    // secret is never sent back, so an empty field means "keep what is
    // stored".
    defaultValues: { name: props.initialName, url: "", secret: "" },
    onSubmit: async (values) => {
      const body: UpdateAdminWebhookRequest = { name: values.name.trim() }
      if (values.url.trim()) body.url = values.url.trim()
      if (props.webhook.provider === "generic" && values.secret) {
        body.secret = values.secret
      }
      await update.save(props.webhook.id, body)
      props.onSaved()
    },
  })

  return (
    <WebhookForm
      form={form}
      saving={update.saving()}
      fallbackError={t("Couldn't save webhook")}
    >
      <WebhookNameField
        id="edit-webhook-name"
        value={form.values.name}
        onValueChange={(value) => form.setValue("name", value)}
      />
      <Field>
        <FieldLabel for="edit-webhook-url">{t("Endpoint URL")}</FieldLabel>
        <Input
          id="edit-webhook-url"
          value={form.values.url}
          onInput={(event) => form.setValue("url", event.currentTarget.value)}
          // The row does not show the stored URL and a phone hides the
          // dialog description, so the empty field is where it stays
          // visible.
          placeholder={props.webhook.url}
          type="url"
        />
        <FieldDescription>
          {t("Leave blank to keep the current URL.")}
        </FieldDescription>
      </Field>
      <Show when={props.webhook.provider === "generic"}>
        <WebhookSecretField
          id="edit-webhook-secret"
          value={form.values.secret}
          onValueChange={(value) => form.setValue("secret", value)}
          description={
            props.webhook.secretSet
              ? t("Leave blank to keep the current secret.")
              : t("Used to sign each payload so your endpoint can verify it.")
          }
        />
      </Show>
    </WebhookForm>
  )
}

type TriggerRender = NonNullable<
  ComponentProps<typeof ResponsiveDialogTrigger>["render"]
>

function WebhookDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Omit when the opener lives elsewhere and drives `open` itself. */
  renderTrigger?: TriggerRender
  title: JSX.Element
  description: JSX.Element
  children: JSX.Element
}) {
  return (
    <ResponsiveDialog open={props.open} onOpenChange={props.onOpenChange}>
      <Show when={props.renderTrigger}>
        {(trigger) => <ResponsiveDialogTrigger render={trigger()} />}
      </Show>
      <ResponsiveDialogContent>
        <ResponsiveDialogHeader>
          <ResponsiveDialogTitle>{props.title}</ResponsiveDialogTitle>
          <ResponsiveDialogDescription>
            {props.description}
          </ResponsiveDialogDescription>
        </ResponsiveDialogHeader>
        {props.children}
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

function WebhookForm<Values extends object>(props: {
  form: Form<Values>
  /** True while the save's action is still settling. */
  saving: boolean
  /** Shown when the save fails without a message of its own. */
  fallbackError: string
  children: JSX.Element
}) {
  const error = () => {
    const cause = props.form.submitError()
    return cause ? errorMessage(cause, props.fallbackError) : null
  }

  return (
    <form onSubmit={(event) => void props.form.handleSubmit(event)}>
      <ResponsiveDialogBody class="flex flex-col gap-4">
        {props.children}
        <FieldError>{error()}</FieldError>
      </ResponsiveDialogBody>
      <AdminDialogFooter
        pending={props.saving || props.form.isSubmitting()}
        failed={Boolean(error())}
        pendingLabel={t("Saving…")}
      >
        {t("Save")}
      </AdminDialogFooter>
    </form>
  )
}

function WebhookNameField(props: {
  id: string
  value: string
  onValueChange: (value: string) => void
  placeholder?: string
}) {
  return (
    <Field>
      <FieldLabel for={props.id}>{t("Name")}</FieldLabel>
      <Input
        id={props.id}
        value={props.value}
        onInput={(event) => props.onValueChange(event.currentTarget.value)}
        placeholder={props.placeholder}
        maxlength={80}
        required
      />
    </Field>
  )
}

function WebhookSecretField(props: {
  id: string
  value: string
  onValueChange: (value: string) => void
  description: JSX.Element
}) {
  return (
    <Field>
      <FieldLabel for={props.id}>{t("Signing secret")}</FieldLabel>
      <Input
        id={props.id}
        value={props.value}
        onInput={(event) => props.onValueChange(event.currentTarget.value)}
        type="password"
        autocomplete="off"
        maxlength={200}
      />
      <FieldDescription>{props.description}</FieldDescription>
    </Field>
  )
}
