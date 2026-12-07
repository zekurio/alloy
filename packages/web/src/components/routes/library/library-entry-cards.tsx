import { type ClipRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { ClipCard } from "@alloy/ui/components/clip-card"
import { GlobeIcon, Link2Icon, LockIcon } from "lucide-react"
import { useMemo } from "react"
import type { ComponentType } from "react"

import type { QueueItem } from "@/components/upload/upload-queue-types"
import { gameHref } from "@/lib/app-paths"
import { clipCardDuration, toClipCardData } from "@/lib/clip-format"
import { formatRelativeTime } from "@/lib/date-format"

import { useClipCardGameLink } from "../../clip/clip-card-links"

type LibrarySource = "link-disabled" | "link-only" | "on-profile"

/** How visible a published clip is, mirroring the privacy picker icons. */
function librarySourceForPrivacy(privacy: ClipRow["privacy"]): LibrarySource {
  if (privacy === "public") return "on-profile"
  if (privacy === "unlisted") return "link-only"
  return "link-disabled"
}

const SOURCE_META = {
  "link-disabled": { icon: LockIcon, label: t("Private") },
  "link-only": { icon: Link2Icon, label: t("Unlisted") },
  "on-profile": { icon: GlobeIcon, label: t("Public") },
} satisfies Record<
  LibrarySource,
  { icon: ComponentType<{ className?: string }>; label: string }
>

function LibraryCardTitle({ title }: { title: string }) {
  return (
    <span className="flex min-w-0 items-center gap-2">
      <span className="truncate">{title}</span>
    </span>
  )
}

/** The thumbnail's tag for a clip that isn't public. Public goes unmarked. */
function LibrarySourceTag({ source }: { source: LibrarySource }) {
  const { icon: SourceIcon, label } = SOURCE_META[source]
  return (
    <>
      <SourceIcon aria-hidden />
      {label}
    </>
  )
}

/** Grid card for a clip that already lives on the server. */
export function UploadedClipCard({
  row,
  transfer,
  onOpen,
  onIntent,
}: {
  row: ClipRow
  transfer?: QueueItem
  onOpen: () => void
  onIntent?: () => void
}) {
  const card = useMemo(() => toClipCardData(row), [row])
  const source = librarySourceForPrivacy(row.privacy)
  const thumbnail =
    transfer?.thumbUrl ?? transfer?.thumbFallbackUrl ?? card.thumbnail
  const thumbnailBlurHash = transfer?.thumbBlurHash ?? card.thumbnailBlurHash
  const gameId = card.gameRef?.slug ?? null
  const renderGameLink = useClipCardGameLink(gameId)
  const gameUrl = gameId ? gameHref(gameId) : null
  return (
    <ClipCard
      title={card.title}
      titleContent={<LibraryCardTitle title={card.title} />}
      author=""
      game={card.game}
      gameIcon={card.gameRef?.iconUrl ?? card.gameRef?.logoUrl ?? null}
      gameHref={gameUrl}
      renderGameLink={renderGameLink}
      views={card.views}
      viewCount={card.viewCount}
      duration={clipCardDuration(row)}
      thumbnail={thumbnail}
      thumbnailSrcSet={
        thumbnail === transfer?.thumbUrl
          ? (transfer?.thumbSrcSet ?? undefined)
          : thumbnail === card.thumbnail
            ? card.thumbnailSrcSet
            : undefined
      }
      thumbnailBlurHash={thumbnailBlurHash}
      fallbackSeed={card.fallbackSeed}
      streamUrl={card.streamUrl}
      thumbnailLabel={t("Edit {title}", { title: card.title })}
      onThumbnailClick={onOpen}
      onThumbnailIntent={onIntent}
      thumbnailTag={
        source === "on-profile" ? undefined : (
          <LibrarySourceTag source={source} />
        )
      }
      // Published, or uploaded if it never was, as other cards date it.
      postedAt={formatRelativeTime(row.publishedAt ?? row.createdAt)}
    />
  )
}
