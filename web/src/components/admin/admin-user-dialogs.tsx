import { t } from "@alloy/i18n"
import { createMemo, Show } from "solid-js"

import { errorMessage } from "@/lib/error-message"
import { createForm } from "@/lib/form"
import { formatQuotaGiB, parseQuotaGiB } from "@/lib/storage-format"
import { Field, FieldError, FieldLabel } from "@/ui/components/field"
import { Input } from "@/ui/components/input"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/ui/components/responsive-dialog"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/ui/components/select"
import { SaveIcon } from "@/ui/icons"

import { AdminDialogFooter } from "./admin-dialog-footer"
import {
  adminUserFieldChanges,
  type AdminUserEditableFields,
  type AdminUserRow,
} from "./admin-user-data"
import { normalizeRole } from "./admin-user-role"

type UserRole = "admin" | "user"

type EditUserValues = {
  quotaGiB: string
  role: UserRole
}

function quotaError(quotaGiB: string): string | undefined {
  try {
    parseQuotaGiB(quotaGiB)
    return undefined
  } catch (cause) {
    return errorMessage(cause, t("Invalid quota"))
  }
}

function editedUserFields(values: EditUserValues): AdminUserEditableFields {
  return {
    role: values.role,
    storageQuotaBytes: parseQuotaGiB(values.quotaGiB),
  }
}

function storedUserValues(user: AdminUserRow): EditUserValues {
  return {
    quotaGiB: formatQuotaGiB(user.storageQuotaBytes),
    role: normalizeRole(user.role),
  }
}

export function EditUserDialog(props: {
  user: AdminUserRow
  busy: boolean
  open: boolean
  onOpenChange: (open: boolean) => void
  onUpdate: (user: AdminUserRow, next: AdminUserEditableFields) => Promise<void>
}) {
  const stored = createMemo(() => storedUserValues(props.user), {
    equals: (a, b) => a.role === b.role && a.quotaGiB === b.quotaGiB,
  })

  return (
    <ResponsiveDialog open={props.open} onOpenChange={props.onOpenChange}>
      <ResponsiveDialogContent variant="secondary">
        {/* Saved changes reseed the draft; closing discards it. */}
        <Show when={stored()} keyed>
          {(initial) => (
            <EditUserForm
              initial={initial}
              user={props.user}
              busy={props.busy}
              onClose={() => props.onOpenChange(false)}
              onUpdate={props.onUpdate}
            />
          )}
        </Show>
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

function EditUserForm(props: {
  /** The stored values the draft starts from; fixed for this form. */
  initial: EditUserValues
  user: AdminUserRow
  busy: boolean
  onClose: () => void
  onUpdate: (user: AdminUserRow, next: AdminUserEditableFields) => Promise<void>
}) {
  const form = createForm<EditUserValues>({
    defaultValues: props.initial,
    validators: { quotaGiB: { onSubmit: quotaError } },
    onSubmit: async (values) => {
      if (props.busy) return
      const next = editedUserFields(values)
      if (adminUserFieldChanges(props.user, next) === null) {
        props.onClose()
        return
      }
      await props.onUpdate(props.user, next)
      props.onClose()
    },
  })
  // An invalid quota keeps Save enabled so submitting can say what is wrong.
  const dirty = createMemo(
    () =>
      quotaError(form.values.quotaGiB) !== undefined ||
      adminUserFieldChanges(props.user, editedUserFields(form.values)) !== null,
  )
  const submitError = () => {
    const invalidQuota = form.errors("quotaGiB")[0]
    if (invalidQuota) return invalidQuota
    const cause = form.submitError()
    return cause ? errorMessage(cause, t("Couldn't update user")) : null
  }

  return (
    <form onSubmit={form.handleSubmit}>
      <ResponsiveDialogHeader>
        <ResponsiveDialogTitle>{t("Edit user")}</ResponsiveDialogTitle>
        <ResponsiveDialogDescription>
          {t("Update role and storage quota for {username}.", {
            username: props.user.username,
          })}
        </ResponsiveDialogDescription>
      </ResponsiveDialogHeader>
      <ResponsiveDialogBody class="flex flex-col gap-4">
        <RoleField
          id={`role-${props.user.id}`}
          value={form.values.role}
          disabled={props.busy}
          onValueChange={(role) => form.setValue("role", role)}
        />
        <FieldError>{submitError()}</FieldError>
        <Field>
          <FieldLabel for={`quota-${props.user.id}`}>
            {t("Storage quota (GiB)")}
          </FieldLabel>
          <Input
            id={`quota-${props.user.id}`}
            type="number"
            min={1}
            step={1}
            value={form.values.quotaGiB}
            placeholder={t("Unlimited")}
            disabled={props.busy}
            onInput={(event) =>
              form.setValue("quotaGiB", event.currentTarget.value)
            }
          />
        </Field>
      </ResponsiveDialogBody>
      <AdminDialogFooter
        pending={props.busy}
        failed={Boolean(submitError())}
        disabled={!dirty()}
        pendingLabel={t("Saving…")}
      >
        <SaveIcon />
        {t("Save")}
      </AdminDialogFooter>
    </form>
  )
}

function RoleField(props: {
  id: string
  value: UserRole
  disabled: boolean
  onValueChange: (role: UserRole) => void
}) {
  return (
    <Field>
      <FieldLabel for={props.id}>{t("Role")}</FieldLabel>
      <Select
        value={props.value}
        onValueChange={(next) => {
          if (next === "admin" || next === "user") props.onValueChange(next)
        }}
        disabled={props.disabled}
      >
        <SelectTrigger id={props.id}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="user">{t("User")}</SelectItem>
          <SelectItem value="admin">{t("Admin")}</SelectItem>
        </SelectContent>
      </Select>
    </Field>
  )
}
