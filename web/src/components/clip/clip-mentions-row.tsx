import { t, tp } from "@alloy/i18n"
import { createMemo, createSignal, For, Show } from "solid-js"

import type { UserSummary } from "@/api/schema.gen"
import { userProfileHref } from "@/lib/app-paths"
import { userChipData } from "@/lib/user-display"
import {
  Avatar,
  AvatarFallback,
  AvatarGroup,
  AvatarImage,
} from "@/ui/components/avatar"
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/ui/components/dialog"
import { cn } from "@/ui/lib/utils"

/** A user mentioned in a clip (legacy `ClipMentionRef`). */
export type ClipMentionRef = UserSummary

function UserAvatar(props: { user: ClipMentionRef; size: "sm" | "md" }) {
  const chip = createMemo(() => userChipData(props.user))
  return (
    <Avatar size={props.size}>
      <Show when={chip().avatar.src}>
        {(src) => <AvatarImage src={src()} alt={chip().name} />}
      </Show>
      <AvatarFallback
        style={{
          "background-color": chip().avatar.bg,
          color: chip().avatar.fg,
        }}
      />
    </Avatar>
  )
}

interface ClipMentionsRowProps {
  mentions: ClipMentionRef[]
}

/** Avatar group + summary text on its own row; opens the full list in a dialog. */
function ClipMentionsRow(props: ClipMentionsRowProps) {
  const [open, setOpen] = createSignal(false)
  const others = () => props.mentions.length - 1

  return (
    <Show when={props.mentions[0]}>
      {(first) => (
        <>
          <div class="-mx-1 flex items-center gap-2 px-1 py-0.5">
            <button
              type="button"
              onClick={() => setOpen(true)}
              class={cn(
                "rounded-md",
                "transition-opacity duration-[var(--duration-fast)] ease-[var(--ease-out)]",
                "hover:opacity-80 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
              )}
              aria-label={t("View tagged users")}
            >
              <AvatarGroup>
                {/* Keyed by id: a refetch hands out new objects for the
                    same users. */}
                <For
                  each={props.mentions.slice(0, 3)}
                  keyed={(user) => user.id}
                >
                  {(user) => <UserAvatar user={user()} size="sm" />}
                </For>
              </AvatarGroup>
            </button>
            <span class="text-foreground-muted text-xs">
              {t("with")}{" "}
              <a
                href={userProfileHref(first().username)}
                class={cn(
                  "font-medium text-foreground",
                  "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
                  "hover:text-accent focus-visible:text-accent focus-visible:outline-none",
                )}
              >
                {first().username}
              </a>
              <Show when={others() > 0}>
                {t(" and {count} {label}", {
                  count: others(),
                  label: tp(others(), "other", "others"),
                })}
              </Show>
            </span>
          </div>

          <MentionsListDialog
            mentions={props.mentions}
            open={open()}
            onOpenChange={setOpen}
          />
        </>
      )}
    </Show>
  )
}

function MentionsListDialog(props: {
  mentions: ClipMentionRef[]
  open: boolean
  onOpenChange: (next: boolean) => void
}) {
  return (
    <Dialog open={props.open} onOpenChange={(next) => props.onOpenChange(next)}>
      {/* On the body, as the legacy portal was: the mobile viewer's forced
          dark subtree must not theme the list. */}
      <DialogContent container={document.body} class="max-w-sm">
        <DialogHeader>
          <DialogTitle>{t("Tagged in clip")}</DialogTitle>
        </DialogHeader>
        <DialogBody class="my-2 max-h-[60vh] overflow-y-auto px-2 py-1">
          <ul class="flex flex-col">
            <For each={props.mentions} keyed={(user) => user.id}>
              {(user) => (
                <li>
                  <a
                    href={userProfileHref(user().username)}
                    onClick={() => props.onOpenChange(false)}
                    class="hover:bg-surface-raised flex items-center gap-3 rounded-md px-2 py-2 text-sm"
                  >
                    <UserAvatar user={user()} size="md" />
                    <span>{userChipData(user()).name}</span>
                  </a>
                </li>
              )}
            </For>
          </ul>
        </DialogBody>
      </DialogContent>
    </Dialog>
  )
}

export { ClipMentionsRow }
