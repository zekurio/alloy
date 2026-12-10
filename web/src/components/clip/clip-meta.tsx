import { t, tp } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { Dynamic } from "@solidjs/web"
import { createSignal, Match, Show, Switch } from "solid-js"

import type {
  ClipPrivacy,
  ClipStatus,
  GameRef,
  UserSummary,
} from "@/api/schema.gen"
import { gameHref, userProfileHref } from "@/lib/app-paths"
import { PRIVACY_BY_VALUE } from "@/lib/clip-fields"
import { reEncodeClip } from "@/lib/clip-queries"
import { Avatar, AvatarFallback, AvatarImage } from "@/ui/components/avatar"
import { Button } from "@/ui/components/button"
import { DropdownMenuItem } from "@/ui/components/dropdown-menu"
import { GameIcon } from "@/ui/components/game-icon"
import {
  CheckIcon,
  CircleAlertIcon,
  MoreVerticalIcon,
  RefreshCwIcon,
  Share2Icon,
} from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import { ClipActionsMenu } from "./clip-actions-menu"
import { ClipMentionsRow } from "./clip-mentions-row"
import { ClipReannounceMenuItem } from "./clip-reannounce-menu-item"
import { ClipTagsRow } from "./clip-tags-row"
import { renderHashtagTokens } from "./description-tokens"
import { useClipAccess } from "./use-clip-access"
import { useClipShare } from "./use-clip-share"

interface ClipMetaProps {
  /** Clip id — powers each field's PATCH and the delete action. */
  clipId: string
  /** Publication status and background encode state gate media actions. */
  status: ClipStatus
  encodeActive: boolean
  authorId: string
  title: string
  game: string
  gameRef: GameRef | null
  description: string | null
  /** Real privacy value. Pill + popover menu are owner-gated inside. */
  privacy: ClipPrivacy
  views: string
  viewCount: number
  postedAt: string
  uploader: {
    /** Username handle — drives `/u/:handle` profile links. */
    handle: string
    name: string
    avatar: {
      /** Uploader's real avatar URL — falls through to the tinted placeholder. */
      src?: string
      bg?: string
      fg?: string
    }
  }
  mentions: UserSummary[]
  /** Structured hashtags, rendered as a chip row below the description. */
  tags: string[]
  onRequestDelete: () => void
  deletePending: boolean
  onEdit: () => void
  /** Whether `downloadAction` renders an item. */
  canDownload?: boolean
  /** Download action for any viewer who can access the clip. */
  downloadAction?: JSX.Element
  /** Viewer dialog close button, level with the title in the panel's corner. */
  closeAction?: JSX.Element
}

function ClipMeta(props: ClipMetaProps) {
  const hasDescription = () =>
    Boolean(props.description && props.description.trim().length > 0)
  const avatarStyle = () => ({
    background: props.uploader.avatar.bg ?? "var(--neutral-200)",
    color: props.uploader.avatar.fg ?? "var(--foreground)",
  })

  return (
    <section class="flex flex-col gap-3">
      {/* Who posted it and in which game on the left, everything you can do
          on the right, then the clip itself: its title, views and age, then
          the author's words. */}
      <div class="flex min-w-0 items-center gap-3">
        <a
          href={userProfileHref(props.uploader.handle)}
          aria-label={t("Open {name}'s profile", { name: props.uploader.name })}
          class="focus-visible:ring-ring flex shrink-0 rounded-full focus-visible:ring-2 focus-visible:outline-none"
        >
          <Avatar size="lg" style={avatarStyle()}>
            <Show when={props.uploader.avatar.src}>
              {(src) => <AvatarImage src={src()} alt="" />}
            </Show>
            <AvatarFallback style={avatarStyle()} />
          </Avatar>
        </a>
        <div class="flex min-w-0 flex-1 flex-col">
          {/* Two 18px lines, so the pair is exactly the avatar's height. */}
          <a
            href={userProfileHref(props.uploader.handle)}
            tabindex={-1}
            class="text-foreground hover:text-accent min-w-0 truncate text-[14px] leading-[18px] font-semibold"
          >
            {props.uploader.name}
          </a>
          <ClipGameLink game={props.game} gameRef={props.gameRef} compact />
        </div>
        <div class="flex shrink-0 items-center gap-0.5">
          <ClipMetaActions
            clipId={props.clipId}
            status={props.status}
            encodeActive={props.encodeActive}
            authorId={props.authorId}
            title={props.title}
            gameRef={props.gameRef}
            privacy={props.privacy}
            onRequestDelete={props.onRequestDelete}
            deletePending={props.deletePending}
            onEdit={props.onEdit}
            canDownload={props.canDownload ?? false}
            downloadAction={props.downloadAction}
          />
          {props.closeAction}
        </div>
      </div>
      <div class="flex min-w-0 flex-col gap-1 pt-1">
        <ClipTitleWithVisibility
          title={props.title}
          privacy={props.privacy}
          heading="h1"
          class="min-w-0"
          titleClassName="text-foreground min-w-0 text-lg leading-6 font-semibold tracking-[-0.01em] wrap-break-word"
        />
        <div class="text-foreground-dim flex items-center gap-x-1.5 text-xs leading-5">
          <ClipStats
            views={props.views}
            viewCount={props.viewCount}
            postedAt={props.postedAt}
          />
        </div>
      </div>

      <Show when={props.mentions.length > 0}>
        <ClipMentionsRow mentions={props.mentions} />
      </Show>

      <Show when={hasDescription()}>
        <p class="text-foreground-muted text-sm leading-relaxed wrap-break-word whitespace-pre-wrap">
          {renderHashtagTokens(props.description ?? "")}
        </p>
      </Show>

      <ClipTagsRow tags={props.tags} class="pt-0.5" />
    </section>
  )
}

interface ClipMetaActionsProps {
  clipId: string
  status: ClipStatus
  encodeActive: boolean
  authorId: string
  title: string
  gameRef: GameRef | null
  privacy: ClipPrivacy
  onRequestDelete: () => void
  deletePending: boolean
  onEdit: () => void
  canDownload: boolean
  downloadAction?: JSX.Element
}

/** Share and the ⋮ menu, beside the title or in the viewer's header. */
function ClipMetaActions(props: ClipMetaActionsProps) {
  const access = useClipAccess(() => props.authorId)
  const [reEncodePending, setReEncodePending] = createSignal(false)
  const share = useClipShare(() => ({
    clipId: props.clipId,
    gameSlug: props.gameRef?.slug ?? null,
    title: props.title,
    privacy: props.privacy,
  }))
  // Icon-only, so the glyph carries the outcome and the label names it.
  const shareState = () => share.feedback().state
  const shareLabel = () =>
    props.privacy === "private"
      ? t("Clip link is disabled")
      : shareState() === "success"
        ? t("Link copied")
        : t("Share clip")

  const reEncode = () => {
    setReEncodePending(true)
    // `reEncodeClip` toasts its own failure and never rejects.
    void reEncodeClip(props.clipId).finally(() => setReEncodePending(false))
  }

  return (
    <>
      <Button
        variant="ghost"
        size="icon"
        onClick={() => void share.share()}
        disabled={props.privacy === "private" || shareState() === "pending"}
        aria-label={shareLabel()}
        title={shareLabel()}
      >
        <Switch fallback={<Share2Icon class="size-4" />}>
          <Match when={shareState() === "success"}>
            <CheckIcon class="text-success size-4" />
          </Match>
          <Match when={shareState() === "error"}>
            <CircleAlertIcon class="text-danger size-4" />
          </Match>
        </Switch>
      </Button>
      <span class="sr-only" role="status">
        {shareState() === "success"
          ? t("Link copied")
          : shareState() === "error"
            ? t("Try again")
            : ""}
      </span>
      <ClipActionsMenu
        renderTrigger={(triggerProps) => (
          <Button
            {...triggerProps}
            variant="ghost"
            size="icon"
            aria-label={t("Clip actions")}
          >
            <MoreVerticalIcon class="size-4" />
          </Button>
        )}
        canManage={access.canManage()}
        deleting={props.deletePending}
        canDownload={props.canDownload}
        downloadAction={props.downloadAction}
        adminActions={
          <Show when={access.isAdmin()}>
            <Show when={props.status === "failed" || props.status === "ready"}>
              <DropdownMenuItem
                onSelect={reEncode}
                disabled={props.encodeActive || reEncodePending()}
              >
                <RefreshCwIcon
                  class={cn(props.encodeActive && "animate-spin")}
                />
                {props.encodeActive ? t("Re-encoding") : t("Re-encode")}
              </DropdownMenuItem>
            </Show>
            <Show when={props.status === "ready" && props.privacy === "public"}>
              <ClipReannounceMenuItem
                clipId={props.clipId}
                disabled={props.encodeActive}
              />
            </Show>
          </Show>
        }
        onEdit={props.onEdit}
        onDelete={props.onRequestDelete}
      />
    </>
  )
}

function ClipStats(props: {
  views: string
  viewCount: number
  postedAt: string
}) {
  return (
    <>
      <span class="tabular-nums">
        {props.views} {tp(props.viewCount, "view", "views")}
      </span>
      <MetaDot />
      <span>{props.postedAt}</span>
    </>
  )
}

function MetaDot() {
  return (
    <span aria-hidden="true" class="text-foreground-faint shrink-0">
      ·
    </span>
  )
}

function ClipGameLink(props: {
  game: string
  gameRef: GameRef | null
  /** A smaller icon and type, for a secondary line. */
  compact?: boolean
}) {
  const body = () => (
    <>
      <GameIcon
        src={props.gameRef?.iconUrl ?? props.gameRef?.logoUrl ?? null}
        name={props.game}
        size={props.compact ? "md" : "sm"}
      />
      <span class="truncate">{props.game}</span>
    </>
  )
  const className = () =>
    cn(
      "inline-flex min-w-0 items-center gap-1.5 font-medium text-foreground",
      props.compact
        ? "text-foreground-dim self-start text-[13px] leading-[18px] font-normal"
        : "max-w-[50%] text-sm leading-4",
    )
  return (
    <Show
      when={props.gameRef}
      fallback={<span class={className()}>{body()}</span>}
    >
      {(gameRef) => (
        <a
          href={gameHref(gameRef().slug)}
          class={cn(
            className(),
            "rounded-sm hover:text-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
          )}
          title={props.game}
        >
          {body()}
        </a>
      )}
    </Show>
  )
}

function ClipVisibilityBadge(props: { privacy: ClipPrivacy; class?: string }) {
  const display = () => PRIVACY_BY_VALUE[props.privacy]

  return (
    <span
      class={cn(
        "text-foreground-muted inline-flex h-5 shrink-0 items-center gap-1.5 rounded-sm bg-surface-raised px-1.5 text-xs leading-none font-semibold",
        props.class,
      )}
      title={display().label}
      aria-label={display().label}
    >
      <Dynamic component={display().icon} class="size-3" aria-hidden="true" />
      {display().label}
    </span>
  )
}

function ClipTitleWithVisibility(props: {
  title: string
  privacy: ClipPrivacy
  heading?: "h1" | "h2"
  class?: string
  titleClassName: string
  badgeClassName?: string
}) {
  return (
    <div
      class={cn(
        "flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1",
        props.class,
      )}
    >
      <Dynamic component={props.heading ?? "h2"} class={props.titleClassName}>
        {props.title}
      </Dynamic>
      <Show when={props.privacy !== "public"}>
        <ClipVisibilityBadge
          privacy={props.privacy}
          class={props.badgeClassName}
        />
      </Show>
    </div>
  )
}

export { ClipGameLink, ClipMeta, ClipTitleWithVisibility, ClipVisibilityBadge }
