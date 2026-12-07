import { type ClipRow, HttpError } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import { Spinner } from "@alloy/ui/components/spinner"
import { cn } from "@alloy/ui/lib/utils"
import { useQuery } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { useMemo } from "react"
import type { ReactNode } from "react"

import { ContentEmptyState } from "@/components/feedback/empty-state"
import { clipHref } from "@/lib/app-paths"
import { useSession } from "@/lib/auth-client"
import { clipGameLabel } from "@/lib/clip-format"
import { clipPermalink } from "@/lib/clip-navigation"
import { formatRelativeTime } from "@/lib/date-format"
import { recommendedClipsQueryOptions } from "@/lib/feed-queries"
import { formatCount } from "@/lib/number-format"
import { userAvatar } from "@/lib/user-display"

import { ClipCardTrigger } from "./clip-card-trigger"
import {
  clipBrowserDownloadActionSupported,
  ClipBrowserDownloadMenuItem,
} from "./clip-download-button"
import {
  clipListEntry,
  type ClipListEntry,
  ClipListProvider,
} from "./clip-list-context"
import { ClipMeta } from "./clip-meta"

export function ClipDetailsPanel({
  row,
  onRequestDelete,
  deletePending,
  onNavigate,
  closeAction,
  contextInHeader = false,
  media,
}: {
  row: ClipRow
  onRequestDelete: () => void
  deletePending: boolean
  onNavigate?: ((entry: ClipListEntry) => void) | null
  /** Viewer dialog close button, slotted into the ClipMeta header row. */
  closeAction?: ReactNode
  /** The viewer's header holds the title, context and actions on wide layouts. */
  contextInHeader?: boolean
  /**
   * The player or image. It heads the left column, with the clip's details
   * scrolling under it, while "More clips" takes the full height beside it.
   */
  media: ReactNode
}) {
  const navigate = useNavigate()
  const { data: session } = useSession()
  const recommendations = useQuery(
    recommendedClipsQueryOptions(row.id, session?.user.id ?? null),
  )
  const entries = useMemo(
    () => (recommendations.data?.items ?? []).map(clipListEntry),
    [recommendations.data],
  )

  function openClip(recommended: ClipRow) {
    const entry = clipListEntry(recommended)
    if (onNavigate) onNavigate(entry)
    else void navigate(clipPermalink(entry.id, entry.gameId))
  }

  return (
    <div className="grid min-h-0 flex-1 lg:grid-cols-[minmax(0,1fr)_var(--clip-modal-sidebar)] lg:grid-rows-[minmax(0,1fr)]">
      {/* Theater column: the media at full width, then everything about the
          clip below it. The column scrolls as one, so a long description
          never squeezes the player. */}
      <div className="flex min-h-0 [scrollbar-width:thin] flex-col overflow-y-auto overscroll-contain">
        <div className="shrink-0">{media}</div>
        <div
          className={cn(
            "px-6 pt-5 pb-8",
            // Wide viewers carry the title in their header, so the strip only
            // shows when there is a description, mentions or tags.
            contextInHeader && !hasClipExtras(row) && "lg:hidden",
          )}
        >
          <ClipMeta
            clipId={row.id}
            status={row.status}
            encodeActive={row.encodeActive}
            authorId={row.authorId}
            title={row.title}
            game={clipGameLabel(row)}
            gameRef={row.gameRef}
            views={formatCount(row.viewCount)}
            viewCount={row.viewCount}
            postedAt={formatRelativeTime(row.publishedAt ?? row.createdAt)}
            privacy={row.privacy}
            description={row.description}
            mentions={row.mentions ?? []}
            tags={row.tags}
            uploader={{
              handle: row.authorUsername,
              name: row.authorUsername,
              avatar: userAvatar({
                id: row.authorId,
                username: row.authorUsername,
                image: row.authorImage,
              }),
            }}
            downloadAction={
              clipBrowserDownloadActionSupported(row) ? (
                <ClipBrowserDownloadMenuItem row={row} />
              ) : undefined
            }
            onEdit={() => {
              void navigate({
                to: "/library/clips/$clipId",
                params: { clipId: row.id },
              })
            }}
            closeAction={closeAction}
            contextInHeader={contextInHeader}
            onRequestDelete={onRequestDelete}
            deletePending={deletePending}
          />
        </div>
      </div>
      {/* "More clips" runs the dialog's full height beside the theater
          column. Size containment keeps its list from setting that height:
          the theater column decides it, and the list scrolls within. */}
      <section
        className="border-border flex min-h-0 flex-col border-l max-lg:border-t max-lg:border-l-0 lg:[contain:size]"
        aria-label={t("More clips")}
      >
        <h2 className="text-foreground shrink-0 px-5 pt-5 pb-4 text-[15px] leading-6 font-semibold">
          {t("More clips")}
        </h2>
        {/* The bottom edge fades out, so a card cut by the dialog reads as
            "more below" rather than as a clipped row. */}
        <div className="flex min-h-0 flex-1 [scrollbar-width:thin] [scrollbar-color:var(--border-strong)_transparent] flex-col gap-4 overflow-y-auto overscroll-contain [mask-image:linear-gradient(to_bottom,black_calc(100%-56px),transparent)] pr-5 pb-12 pl-5">
          {recommendations.isPending ? (
            <div role="status" aria-label={t("Loading")}>
              <Spinner className="size-5" />
            </div>
          ) : recommendations.error instanceof HttpError &&
            recommendations.error.status === 401 ? (
            <Link
              to="/login"
              search={{ redirect: clipHref(row.gameRef?.slug ?? null, row.id) }}
              className="text-accent text-sm hover:underline"
            >
              {t("Sign in to see recommendations")}
            </Link>
          ) : recommendations.isError ? (
            <div className="text-foreground-muted text-sm" role="status">
              <p>{t("Couldn't load recommendations")}</p>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  void recommendations.refetch()
                }}
              >
                {t("Retry")}
              </Button>
            </div>
          ) : entries.length === 0 ? (
            <ContentEmptyState
              seed={`recommendations-${row.id}-empty`}
              size="sm"
              title={t("No other videos yet")}
            />
          ) : (
            <ClipListProvider
              listKey={`recommendations:${row.id}`}
              entries={entries}
            >
              {entries.map((entry) => (
                <ClipCardTrigger
                  key={entry.id}
                  row={entry.row}
                  metaVariant="compact"
                  onOpen={openClip}
                />
              ))}
            </ClipListProvider>
          )}
        </div>
      </section>
    </div>
  )
}

function hasClipExtras(row: ClipRow) {
  return (
    Boolean(row.description?.trim()) ||
    (row.mentions?.length ?? 0) > 0 ||
    row.tags.length > 0
  )
}
