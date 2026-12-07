import { type ClipRow, HttpError } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import { Spinner } from "@alloy/ui/components/spinner"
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
  media,
}: {
  row: ClipRow
  onRequestDelete: () => void
  deletePending: boolean
  onNavigate?: ((entry: ClipListEntry) => void) | null
  /** Viewer dialog close button, level with the title. */
  closeAction?: ReactNode
  /**
   * The player or image. It fills the left column and sets the sheet's
   * height; the clip's panel runs beside it.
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
      <div className="min-w-0 self-center">{media}</div>
      {/* The clip's panel: its details, then "More clips", scrolling as one.
          Size containment keeps the panel from setting the sheet's height:
          the media decides it. */}
      <aside className="border-border flex min-h-0 [scrollbar-width:thin] [scrollbar-color:var(--border-strong)_transparent] flex-col overflow-y-auto overscroll-contain border-l max-lg:border-t max-lg:border-l-0 lg:[contain:size]">
        <div className="border-border border-b px-5 pt-4 pb-5">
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
            onRequestDelete={onRequestDelete}
            deletePending={deletePending}
          />
        </div>
        <section aria-label={t("More clips")} className="flex flex-col">
          <h2 className="text-foreground px-5 pt-4 pb-3 text-[15px] leading-6 font-semibold">
            {t("More clips")}
          </h2>
          <div className="flex flex-col gap-4 px-5 pb-5">
            {recommendations.isPending ? (
              <div role="status" aria-label={t("Loading")}>
                <Spinner className="size-5" />
              </div>
            ) : recommendations.error instanceof HttpError &&
              recommendations.error.status === 401 ? (
              <Link
                to="/login"
                search={{
                  redirect: clipHref(row.gameRef?.slug ?? null, row.id),
                }}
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
      </aside>
    </div>
  )
}
