import {
  type ClipGameRef,
  type ClipPrivacy,
  type ClipRow,
  clipRenditionFileUrl,
  clipSourceFileUrl,
  clipThumbnailSrcSet,
  clipThumbnailUrl,
} from "@alloy/api"
import { t } from "@alloy/i18n"

import { formatRelativeTime } from "./date-format"
import { canPlaySource } from "./media-capability"
import { formatMediaDurationMs } from "./media-time"
import { formatCount } from "./number-format"
import { displayName, type UserAvatar, userAvatar } from "./user-display"

interface ClipCardData {
  clipId: string
  title: string
  game: string
  gameSlug: string | null
  gameRef: ClipGameRef | null
  /** Display label for the author. */
  author: string
  /** Lowercase handle (`user.username`) — always use this for profile links. */
  authorUsername: string
  authorId: string
  /** Uploader's avatar image URL when set — `null` when none is available. */
  authorImage: string | null
  authorAvatar: UserAvatar
  views: string
  viewCount: number
  postedAt: string
  /** Full-size poster URL; omitted when the clip has no `thumbKey` yet. */
  thumbnail?: string
  /** Resized copies of `thumbnail`, for a responsive `<img>`. */
  thumbnailSrcSet?: string
  thumbnailBlurHash: string | null
  fallbackSeed: string | number
  /** Stream URL used for the hover-to-play preview. */
  streamUrl: string
  /** Stored privacy setting — whether the card surfaces it is up to the caller. */
  privacy: ClipPrivacy
  description: string | null
}

export function clipGameLabel(row: Pick<ClipRow, "gameRef" | "game">): string {
  return row.gameRef?.name ?? row.game ?? t("Uncategorised")
}

/**
 * Hover previews are muted, small, and often several at once — the lowest
 * rendition tier this browser can decode is plenty and a large bandwidth win
 * over the full stream, which stays the fallback for clips without a playable
 * rendition.
 */
function previewStreamUrl(row: ClipRow): string {
  if (row.mediaKind === "image") return ""
  const playable = row.renditions.filter((rendition) =>
    canPlaySource("video/mp4", rendition.codecs),
  )
  const lowest = playable[playable.length - 1]
  if (!lowest) {
    return clipSourceFileUrl(
      row.id,
      window.location.origin,
      row.sourceVersion ?? undefined,
    )
  }
  return clipRenditionFileUrl(
    row.id,
    lowest.name,
    window.location.origin,
    lowest.version,
  )
}

export function toClipCardData(row: ClipRow, now?: number): ClipCardData {
  const game = clipGameLabel(row)
  const authorAvatar = userAvatar({
    id: row.authorId,
    username: row.authorUsername,
    image: row.authorImage,
  })
  return {
    clipId: row.id,
    title: row.title,
    game,
    gameSlug: row.gameRef?.slug ?? null,
    gameRef: row.gameRef,
    author: displayName({
      username: row.authorUsername,
      displayName: row.authorDisplayName,
    }),
    authorUsername: row.authorUsername,
    authorId: row.authorId,
    authorImage: authorAvatar.src ?? null,
    authorAvatar,
    views: formatCount(row.viewCount),
    viewCount: row.viewCount,
    postedAt: formatRelativeTime(row.publishedAt ?? row.createdAt, now),
    thumbnail: row.thumbKey
      ? clipThumbnailUrl(
          row.id,
          window.location.origin,
          row.thumbVersion ?? undefined,
        )
      : undefined,
    thumbnailSrcSet: row.thumbKey
      ? clipThumbnailSrcSet(
          row.id,
          window.location.origin,
          row.thumbVersion ?? undefined,
        )
      : undefined,
    thumbnailBlurHash: row.thumbBlurHash,
    fallbackSeed: row.gameId ?? row.id,
    streamUrl: previewStreamUrl(row),
    privacy: row.privacy,
    description: row.description,
  }
}

/** A video's length for its card's thumbnail badge; stills have none. */
export function clipCardDuration(row: ClipRow): string | undefined {
  if (row.mediaKind !== "video" || row.durationMs === null) return undefined
  return formatMediaDurationMs(row.durationMs)
}
