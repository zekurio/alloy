import type {
  ClipGameRef,
  ClipMentionRef,
  ClipPrivacy,
  ClipStatus,
} from "@alloy/api"
import { t, tp } from "@alloy/i18n"
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "@alloy/ui/components/avatar"
import { Button } from "@alloy/ui/components/button"
import { DropdownMenuItem } from "@alloy/ui/components/dropdown-menu"
import { GameIcon } from "@alloy/ui/components/game-icon"
import { cn } from "@alloy/ui/lib/utils"
import { Link } from "@tanstack/react-router"
import {
  CheckIcon,
  CircleAlertIcon,
  MoreVerticalIcon,
  RefreshCwIcon,
  Share2Icon,
} from "lucide-react"
import type { ReactNode } from "react"

import { PRIVACY_BY_VALUE } from "@/lib/clip-fields"
import { useReEncodeClipMutation } from "@/lib/clip-queries"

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
  gameRef: ClipGameRef | null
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
  mentions: ClipMentionRef[]
  /** Structured hashtags, rendered as a chip row below the description. */
  tags: string[]
  onRequestDelete: () => void
  deletePending: boolean
  onEdit: () => void
  /** Download action for any viewer who can access the clip. */
  downloadAction?: ReactNode
  /** Viewer dialog close button, level with the title in the panel's corner. */
  closeAction?: ReactNode
}

function ClipMeta({
  clipId,
  status,
  encodeActive,
  authorId,
  title,
  game,
  gameRef,
  description,
  privacy,
  views,
  viewCount,
  postedAt,
  uploader,
  mentions,
  tags,
  onRequestDelete,
  deletePending,
  onEdit,
  downloadAction,
  closeAction,
}: ClipMetaProps) {
  const hasDescription = Boolean(description && description.trim().length > 0)
  const avatarStyle = {
    background: uploader.avatar.bg ?? "var(--neutral-200)",
    color: uploader.avatar.fg ?? "var(--foreground)",
  } as const

  return (
    <section className="flex flex-col gap-3">
      {/* Who posted it and in which game on the left, everything you can do
          on the right, then the clip itself: its title, views and age, then
          the author's words. */}
      <div className="flex min-w-0 items-center gap-3">
        <Link
          to="/u/$username"
          params={{ username: uploader.handle }}
          aria-label={t("Open {name}'s profile", { name: uploader.name })}
          className="focus-visible:ring-ring flex shrink-0 rounded-full focus-visible:ring-2 focus-visible:outline-none"
        >
          <Avatar size="lg" style={avatarStyle}>
            {uploader.avatar.src ? (
              <AvatarImage src={uploader.avatar.src} alt="" />
            ) : null}
            <AvatarFallback style={avatarStyle} />
          </Avatar>
        </Link>
        <div className="flex min-w-0 flex-1 flex-col">
          {/* Two 18px lines, so the pair is exactly the avatar's height and
              both names start on the same edge. */}
          <Link
            to="/u/$username"
            params={{ username: uploader.handle }}
            tabIndex={-1}
            className="text-foreground hover:text-accent min-w-0 truncate text-[14px] leading-[18px] font-semibold"
          >
            {uploader.name}
          </Link>
          <ClipGameLink game={game} gameRef={gameRef} compact />
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <ClipMetaActions
            clipId={clipId}
            status={status}
            encodeActive={encodeActive}
            authorId={authorId}
            title={title}
            gameRef={gameRef}
            privacy={privacy}
            onRequestDelete={onRequestDelete}
            deletePending={deletePending}
            onEdit={onEdit}
            downloadAction={downloadAction}
          />
          {closeAction}
        </div>
      </div>
      <div className="flex min-w-0 flex-col gap-1 pt-1">
        <ClipTitleWithVisibility
          title={title}
          privacy={privacy}
          heading="h1"
          className="min-w-0"
          titleClassName="text-foreground min-w-0 text-lg leading-6 font-semibold tracking-[-0.01em] wrap-break-word"
        />
        <div className="text-foreground-dim flex items-center gap-x-1.5 text-xs leading-5">
          <ClipStats views={views} viewCount={viewCount} postedAt={postedAt} />
        </div>
      </div>

      {mentions.length > 0 ? <ClipMentionsRow mentions={mentions} /> : null}

      {hasDescription ? (
        <p className="text-foreground-muted text-sm leading-relaxed wrap-break-word whitespace-pre-wrap">
          {renderHashtagTokens(description ?? "")}
        </p>
      ) : null}

      <ClipTagsRow tags={tags} className="pt-0.5" />
    </section>
  )
}

interface ClipMetaActionsProps {
  clipId: string
  status: ClipStatus
  encodeActive: boolean
  authorId: string
  title: string
  gameRef: ClipGameRef | null
  privacy: ClipPrivacy
  onRequestDelete: () => void
  deletePending: boolean
  onEdit: () => void
  downloadAction?: ReactNode
}

/** Share and the ⋮ menu, beside the title or in the viewer's header. */
function ClipMetaActions({
  clipId,
  status,
  encodeActive,
  authorId,
  title,
  gameRef,
  privacy,
  onRequestDelete,
  deletePending,
  onEdit,
  downloadAction,
}: ClipMetaActionsProps) {
  const { isAdmin, canManage } = useClipAccess(authorId)
  const reEncodeMutation = useReEncodeClipMutation()
  const share = useClipShare({
    clipId,
    gameSlug: gameRef?.slug ?? null,
    title,
    privacy,
  })
  // Icon-only, so the glyph carries the outcome and the label names it.
  const shareState = share.feedback.state
  const shareLabel =
    privacy === "private"
      ? t("Clip link is disabled")
      : shareState === "success"
        ? t("Link copied")
        : t("Share clip")

  return (
    <>
      <Button
        variant="ghost"
        size="icon"
        onClick={share.share}
        disabled={privacy === "private" || shareState === "pending"}
        aria-label={shareLabel}
        title={shareLabel}
      >
        {shareState === "success" ? (
          <CheckIcon className="text-success size-4" />
        ) : shareState === "error" ? (
          <CircleAlertIcon className="text-danger size-4" />
        ) : (
          <Share2Icon className="size-4" />
        )}
      </Button>
      <span className="sr-only" role="status">
        {shareState === "success"
          ? t("Link copied")
          : shareState === "error"
            ? t("Try again")
            : ""}
      </span>
      <ClipActionsMenu
        trigger={
          <Button variant="ghost" size="icon" aria-label={t("Clip actions")}>
            <MoreVerticalIcon className="size-4" />
          </Button>
        }
        canManage={canManage}
        deleting={deletePending}
        downloadAction={downloadAction}
        adminActions={
          isAdmin ? (
            <>
              {status === "failed" || status === "ready" ? (
                <DropdownMenuItem
                  onClick={() => reEncodeMutation.mutate({ clipId })}
                  disabled={encodeActive || reEncodeMutation.isPending}
                >
                  <RefreshCwIcon
                    className={cn(encodeActive && "animate-spin")}
                  />
                  {encodeActive ? t("Re-encoding") : t("Re-encode")}
                </DropdownMenuItem>
              ) : null}
              {status === "ready" && privacy === "public" ? (
                <ClipReannounceMenuItem
                  clipId={clipId}
                  disabled={encodeActive}
                />
              ) : null}
            </>
          ) : null
        }
        onEdit={onEdit}
        onDelete={onRequestDelete}
      />
    </>
  )
}

function ClipStats({
  views,
  viewCount,
  postedAt,
}: {
  views: string
  viewCount: number
  postedAt: string
}) {
  return (
    <>
      <span className="tabular-nums">
        {views} {tp(viewCount, "view", "views")}
      </span>
      <MetaDot />
      <span>{postedAt}</span>
    </>
  )
}

function MetaDot() {
  return (
    <span aria-hidden="true" className="text-foreground-faint shrink-0">
      ·
    </span>
  )
}

function ClipGameLink({
  game,
  gameRef,
  compact = false,
}: {
  game: string
  gameRef: ClipGameRef | null
  /** A smaller icon and type, for a secondary line. */
  compact?: boolean
}) {
  // The compact line sits under a name, so it drops the icon to keep both
  // names on one left edge.
  const body = (
    <>
      {compact ? null : (
        <GameIcon
          src={gameRef?.iconUrl ?? gameRef?.logoUrl ?? null}
          name={game}
          size="sm"
        />
      )}
      <span className="truncate">{game}</span>
    </>
  )
  const className = cn(
    "inline-flex min-w-0 items-center gap-1.5 font-medium text-foreground",
    compact
      ? "text-foreground-dim self-start text-[13px] leading-[18px] font-normal"
      : "max-w-[50%] text-sm leading-4",
  )
  return gameRef ? (
    <Link
      to="/games/$gameId"
      params={{ gameId: gameRef.slug }}
      className={cn(
        className,
        "rounded-sm hover:text-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
      )}
      title={game}
    >
      {body}
    </Link>
  ) : (
    <span className={className}>{body}</span>
  )
}

function ClipVisibilityBadge({
  privacy,
  className,
}: {
  privacy: ClipPrivacy
  className?: string
}) {
  const display = PRIVACY_BY_VALUE[privacy]
  const Icon = display.icon

  return (
    <span
      className={cn(
        "text-foreground-muted inline-flex h-5 shrink-0 items-center gap-1.5 rounded-sm bg-surface-raised px-1.5 text-xs leading-none font-semibold",
        className,
      )}
      title={display.label}
      aria-label={display.label}
    >
      <Icon className="size-3" aria-hidden />
      {display.label}
    </span>
  )
}

function ClipTitleWithVisibility({
  title,
  privacy,
  heading: Heading = "h2",
  className,
  titleClassName,
  badgeClassName,
}: {
  title: string
  privacy: ClipPrivacy
  heading?: "h1" | "h2"
  className?: string
  titleClassName: string
  badgeClassName?: string
}) {
  return (
    <div
      className={cn(
        "flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1",
        className,
      )}
    >
      <Heading className={titleClassName}>{title}</Heading>
      {privacy !== "public" ? (
        <ClipVisibilityBadge privacy={privacy} className={badgeClassName} />
      ) : null}
    </div>
  )
}

export { ClipGameLink, ClipMeta, ClipTitleWithVisibility, ClipVisibilityBadge }
