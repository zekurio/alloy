import type { ClipRow } from "@alloy/api"
import { UNCATEGORISED_GAME_SLUG } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import { ClipCard } from "@alloy/ui/components/clip-card"
import { useQueryClient } from "@tanstack/react-query"
import { memo, useCallback, useMemo } from "react"

import { clipHref, gameHref, userProfileHref } from "@/lib/app-paths"
import { clientLogger } from "@/lib/client-log"
import { PRIVACY_BY_VALUE } from "@/lib/clip-fields"
import { clipCardDuration, toClipCardData } from "@/lib/clip-format"
import { useOpenClipDialog } from "@/lib/clip-navigation"
import { warmClipDetailCache } from "@/lib/clip-queries"

import { useClipCardAuthorLink, useClipCardGameLink } from "./clip-card-links"
import { setActiveClipList, useClipList } from "./clip-list-context"

export type ClipCardHiddenField = "author" | "game"

interface ClipCardTriggerProps {
  row: ClipRow
  className?: string
  metaVariant?: "default" | "gallery" | "compact"
  showVisibilityStatus?: boolean
  /**
   * Leaves out an attribution the page already states: the author on a
   * profile, the game on a game page.
   */
  hide?: ClipCardHiddenField
  onOpen?: (row: ClipRow) => void
}

export const ClipCardTrigger = memo(function ClipCardTrigger({
  row,
  className,
  metaVariant = "default",
  showVisibilityStatus = false,
  hide,
  onOpen,
}: ClipCardTriggerProps) {
  const queryClient = useQueryClient()
  const openClipDialog = useOpenClipDialog()
  const list = useClipList()
  const card = useMemo(() => toClipCardData(row), [row])

  const gameId = card.gameRef?.slug ?? UNCATEGORISED_GAME_SLUG
  // The same canonical link the share button copies.
  const permalink = clipHref(card.gameRef?.slug ?? null, card.clipId)
  const gameLink = gameId ? gameHref(gameId) : null
  const authorHref = card.authorUsername
    ? userProfileHref(card.authorUsername)
    : null
  const renderAuthorLink = useClipCardAuthorLink(card.authorUsername)
  const renderGameLink = useClipCardGameLink(gameId)

  const preloadClip = useCallback(() => {
    warmClipDetailCache(queryClient, row)
  }, [queryClient, row])

  const handleThumbnailClick = useCallback(() => {
    preloadClip()
    setActiveClipList(list)
    if (onOpen) {
      onOpen(row)
      return
    }
    openClipDialog(card.clipId, gameId)
  }, [openClipDialog, gameId, card.clipId, list, preloadClip, onOpen, row])

  const handlePreviewError = useCallback((cause: unknown) => {
    clientLogger.warn("[clip-card] Hover preview playback failed.", cause)
  }, [])

  return (
    <ClipCard
      imageAspectRatio={
        row.mediaKind === "image"
          ? (row.width ?? 16) / (row.height ?? 9)
          : undefined
      }
      className={className}
      title={card.title}
      author={hide === "author" ? undefined : card.author}
      authorImage={card.authorImage}
      authorAvatarBg={card.authorAvatar.bg}
      authorAvatarFg={card.authorAvatar.fg}
      authorHref={authorHref}
      renderAuthorLink={renderAuthorLink}
      game={hide === "game" ? "" : card.game}
      gameIcon={card.gameRef?.iconUrl ?? card.gameRef?.logoUrl ?? null}
      gameHref={gameLink}
      renderGameLink={renderGameLink}
      views={card.views}
      viewCount={card.viewCount}
      postedAt={card.postedAt}
      duration={clipCardDuration(row)}
      thumbnail={card.thumbnail}
      thumbnailSrcSet={card.thumbnailSrcSet}
      thumbnailBlurHash={card.thumbnailBlurHash}
      fallbackSeed={card.fallbackSeed}
      streamUrl={card.streamUrl}
      metaVariant={metaVariant}
      onThumbnailClick={handleThumbnailClick}
      onTitleClick={handleThumbnailClick}
      href={permalink}
      onThumbnailIntent={preloadClip}
      onTitleIntent={preloadClip}
      onPreviewError={handlePreviewError}
      thumbnailLabel={
        row.mediaKind === "image"
          ? t("Open screenshot: {title}", { title: card.title })
          : t("Play clip: {title}", { title: card.title })
      }
      titleLabel={t("Open clip: {title}", { title: card.title })}
      thumbnailTag={
        showVisibilityStatus && card.privacy !== "public" ? (
          <ClipCardVisibilityStatus privacy={card.privacy} />
        ) : undefined
      }
    />
  )
})

function ClipCardVisibilityStatus({
  privacy,
}: {
  privacy: Exclude<ClipRow["privacy"], "public">
}) {
  const display = PRIVACY_BY_VALUE[privacy]
  const Icon = display.icon

  return (
    <>
      <Icon aria-hidden />
      {display.label}
    </>
  )
}
