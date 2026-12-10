import { t, tp } from "@alloy/i18n"
import { createMemo, createSignal, For, Show } from "solid-js"

import { formatUsage, quotaToneClasses } from "@/components/storage-quota"
import { errorMessage } from "@/lib/error-message"
import { publicConfig } from "@/lib/public-config"
import { storageUsagePercent, storageUsageTone } from "@/lib/storage-format"
import { displayName, userAvatar } from "@/lib/user-display"
import { Badge } from "@/ui/components/badge"
import { Button } from "@/ui/components/button"
import { Card } from "@/ui/components/card"
import { ConfirmActionDialog } from "@/ui/components/confirm-action-dialog"
import { ConfirmDeleteDialog } from "@/ui/components/confirm-delete-dialog"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/ui/components/dropdown-menu"
import { Progress } from "@/ui/components/progress"
import {
  KeyRoundIcon,
  MoreVerticalIcon,
  PencilIcon,
  Trash2Icon,
  UserCheckIcon,
  UserIcon,
  UserXIcon,
} from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import { createMutation } from "./admin-mutation"
import { PasskeyLinkDialog } from "./admin-passkey-link"
import {
  adminUserIsBanned,
  type AdminUserEditableFields,
  type AdminUserRow,
} from "./admin-user-data"
import { EditUserDialog } from "./admin-user-dialogs"

interface UsersListProps {
  users: AdminUserRow[]
  currentUserId: string
  busyId: string | null
  onUpdate: (user: AdminUserRow, next: AdminUserEditableFields) => Promise<void>
  onToggleStatus: (user: AdminUserRow) => Promise<void>
  onDelete: (user: AdminUserRow) => Promise<void>
}

export function UsersList(props: UsersListProps) {
  return (
    <div class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,360px),1fr))] gap-3">
      <For each={props.users} keyed={(user) => user.id}>
        {(user) => (
          <UserCard
            user={user()}
            currentUserId={props.currentUserId}
            busy={props.busyId === user().id}
            onUpdate={props.onUpdate}
            onToggleStatus={props.onToggleStatus}
            onDelete={props.onDelete}
          />
        )}
      </For>
    </div>
  )
}

type UserDialog = "edit" | "passkey-link" | "status" | "delete"

function UserCard(props: {
  user: AdminUserRow
  currentUserId: string
  busy: boolean
  onUpdate: (user: AdminUserRow, next: AdminUserEditableFields) => Promise<void>
  onToggleStatus: (user: AdminUserRow) => Promise<void>
  onDelete: (user: AdminUserRow) => Promise<void>
}) {
  const [openDialog, setOpenDialog] = createSignal<UserDialog | null>(null)
  const isSelf = () => props.user.id === props.currentUserId
  const isBanned = () => adminUserIsBanned(props.user)
  const name = () => displayName(props.user)
  const avatar = createMemo(() => userAvatar(props.user))
  const tone = createMemo(() =>
    quotaToneClasses(
      storageUsageTone(
        props.user.storageUsedBytes,
        props.user.storageQuotaBytes,
      ),
    ),
  )
  const dialogOpenChange = (dialog: UserDialog) => (next: boolean) =>
    setOpenDialog(next ? dialog : null)

  return (
    <Card class="flex-row items-center gap-4 p-4">
      <div class="bg-surface-sunken size-16 shrink-0 overflow-hidden rounded-md">
        <Show
          when={avatar().src}
          fallback={
            <div
              aria-hidden="true"
              class="grid size-full place-items-center"
              style={{ background: avatar().bg, color: avatar().fg }}
            >
              <UserIcon class="size-1/2" />
            </div>
          }
        >
          {(src) => (
            <img
              src={src()}
              alt=""
              class="size-full object-cover"
              loading="lazy"
            />
          )}
        </Show>
      </div>
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2">
          <span class="truncate text-base font-semibold" title={name()}>
            {name()}
          </span>
          <Show when={props.user.status === "disabled"}>
            <Badge variant="danger" size="text" class="shrink-0">
              {isBanned() ? t("Banned") : t("Disabled")}
            </Badge>
          </Show>
        </div>
        <div
          class="text-foreground-muted truncate text-sm"
          title={props.user.username}
        >
          {props.user.username}
        </div>
        <div class="text-foreground-faint mt-1 flex items-center justify-between gap-2 text-xs tabular-nums">
          <span class="shrink-0">
            {props.user.clipCount} {tp(props.user.clipCount, "clip", "clips")}
          </span>
          <span class={cn("truncate transition-colors", tone().text)}>
            {formatUsage(
              props.user.storageUsedBytes,
              props.user.storageQuotaBytes,
            )}
          </span>
        </div>
        <Show when={props.user.storageQuotaBytes !== null}>
          <Progress
            class="mt-1.5"
            value={storageUsagePercent(
              props.user.storageUsedBytes,
              props.user.storageQuotaBytes,
            )}
            indicatorClassName={tone().indicator}
            aria-label={t("Storage")}
          />
        </Show>
      </div>
      <div class="shrink-0">
        <DropdownMenu>
          <DropdownMenuTrigger
            disabled={props.busy}
            render={(triggerProps) => (
              <Button
                {...triggerProps}
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={t("User actions")}
              >
                <MoreVerticalIcon class="size-3.5" />
              </Button>
            )}
          />
          <DropdownMenuContent align="end" sideOffset={6}>
            <DropdownMenuItem onSelect={() => setOpenDialog("edit")}>
              <PencilIcon /> {t("Edit user")}
            </DropdownMenuItem>
            <Show when={publicConfig().passkeyEnabled}>
              <DropdownMenuItem onSelect={() => setOpenDialog("passkey-link")}>
                <KeyRoundIcon /> {t("Create passkey link")}
              </DropdownMenuItem>
            </Show>
            {/* Locking yourself out of the instance is never the intent. */}
            <DropdownMenuItem
              disabled={isSelf()}
              onSelect={() => setOpenDialog("status")}
            >
              {isBanned() ? <UserCheckIcon /> : <UserXIcon />}
              {isBanned() ? t("Unban user") : t("Ban user")}
            </DropdownMenuItem>
            <DropdownMenuItem
              variant="destructive"
              disabled={isSelf()}
              onSelect={() => setOpenDialog("delete")}
            >
              <Trash2Icon /> {t("Delete user")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>

        <EditUserDialog
          user={props.user}
          busy={props.busy}
          open={openDialog() === "edit"}
          onOpenChange={dialogOpenChange("edit")}
          onUpdate={props.onUpdate}
        />
        <PasskeyLinkDialog
          user={props.user}
          open={openDialog() === "passkey-link"}
          onOpenChange={dialogOpenChange("passkey-link")}
        />
        <ToggleUserStatusDialog
          user={props.user}
          busy={props.busy}
          open={openDialog() === "status"}
          onOpenChange={dialogOpenChange("status")}
          onToggleStatus={props.onToggleStatus}
        />
        <DeleteUserDialog
          user={props.user}
          busy={props.busy}
          open={openDialog() === "delete"}
          onOpenChange={dialogOpenChange("delete")}
          onDelete={props.onDelete}
        />
      </div>
    </Card>
  )
}

function ToggleUserStatusDialog(props: {
  user: AdminUserRow
  busy: boolean
  open: boolean
  onOpenChange: (open: boolean) => void
  onToggleStatus: (user: AdminUserRow) => Promise<void>
}) {
  const isBanned = () => adminUserIsBanned(props.user)
  const toggle = createMutation(async () => {
    await props.onToggleStatus(props.user)
    props.onOpenChange(false)
  })

  return (
    <ConfirmActionDialog
      open={props.open}
      onOpenChange={(next) => {
        props.onOpenChange(next)
        if (!next) toggle.reset()
      }}
      title={
        isBanned()
          ? t("Unban {username}?", { username: props.user.username })
          : t("Ban {username}?", { username: props.user.username })
      }
      description={
        isBanned()
          ? t(
              "They'll be able to sign in and their clips will be visible again.",
            )
          : t(
              "They won't be able to sign in and their clips will be hidden. Their data is kept and you can unban them later.",
            )
      }
      confirmLabel={isBanned() ? t("Unban") : t("Ban")}
      pendingLabel={isBanned() ? t("Unban") : t("Ban")}
      pending={props.busy}
      error={
        toggle.error()
          ? errorMessage(toggle.error(), t("Couldn't update user"))
          : null
      }
      confirmVariant={isBanned() ? "primary" : "destructive"}
      onConfirm={() => toggle.mutate()}
    />
  )
}

function DeleteUserDialog(props: {
  user: AdminUserRow
  busy: boolean
  open: boolean
  onOpenChange: (open: boolean) => void
  onDelete: (user: AdminUserRow) => Promise<void>
}) {
  const remove = createMutation(async () => {
    await props.onDelete(props.user)
    props.onOpenChange(false)
  })

  return (
    <ConfirmDeleteDialog
      open={props.open}
      onOpenChange={(next) => {
        props.onOpenChange(next)
        if (!next) remove.reset()
      }}
      title={t("Delete {username}?", { username: props.user.username })}
      description={t(
        "This removes their sessions and clips. It can't be undone.",
      )}
      confirmLabel={t("Delete")}
      pendingLabel={t("Deleting…")}
      pending={props.busy}
      error={
        remove.error()
          ? errorMessage(remove.error(), t("Couldn't remove user"))
          : null
      }
      onConfirm={() => remove.mutate()}
    />
  )
}
