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
}: {
  row: ClipRow
  onRequestDelete: () => void
  deletePending: boolean
  onNavigate?: ((entry: ClipListEntry) => void) | null
  /** Viewer dialog close button, slotted into the ClipMeta header row. */
  closeAction?: ReactNode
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
    <div className="flex min-h-0 flex-1 flex-col gap-6">
      {/*
       * Clip metadata is pinned and only the recommendations scroll. Both the
       * header and the description are user-written, so this block caps its
       * height: past the cap it scrolls inside itself instead of pushing the
       * list out of reach.
       */}
      <div className="max-h-[calc(100%-10rem)] shrink-0 overflow-y-auto overscroll-contain px-5 pt-5">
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
      {/* The heading stays put while the list scrolls under it; an always-on
          thin scrollbar says the list continues past the panel's edge. */}
      <section
        className="flex min-h-0 flex-1 flex-col"
        aria-label={t("More clips")}
      >
        <h2 className="border-border text-foreground-dim mx-5 shrink-0 border-t pt-5 pb-3 text-sm font-medium">
          {t("More clips")}
        </h2>
        <div className="flex min-h-0 flex-1 [scrollbar-width:thin] [scrollbar-color:var(--border-strong)_transparent] flex-col gap-4 overflow-y-scroll overscroll-contain [mask-image:linear-gradient(to_bottom,black_calc(100%-2.5rem),transparent)] pr-3 pb-10 pl-5">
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
