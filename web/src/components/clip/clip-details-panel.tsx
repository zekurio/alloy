import { t } from "@alloy/i18n"
import { revalidate, useNavigate } from "@solidjs/router"
import type { JSX } from "@solidjs/web"
import { createMemo, Errored, For, Loading, Show } from "solid-js"

import { isApiError } from "@/api/client"
import { ContentEmptyState } from "@/components/feedback/empty-state"
import { clipHref } from "@/lib/app-paths"
import { clipGameLabel } from "@/lib/clip-format"
import { clipPermalink } from "@/lib/clip-navigation"
import type { ClipRow } from "@/lib/clip-queries"
import { formatRelativeTime } from "@/lib/date-format"
import { getRecommendedClips } from "@/lib/feed-queries"
import { formatCount } from "@/lib/number-format"
import { currentSession } from "@/lib/session"
import { userAvatar } from "@/lib/user-display"
import { Button } from "@/ui/components/button"
import { Spinner } from "@/ui/components/spinner"

import { ClipCardTrigger } from "./clip-card-trigger"
import {
  clipBrowserDownloadActionSupported,
  ClipBrowserDownloadMenuItem,
} from "./clip-download-button"
import {
  clipListEntry,
  ClipListProvider,
  type ClipListEntry,
} from "./clip-list-context"
import { ClipMeta } from "./clip-meta"

export function ClipDetailsPanel(props: {
  row: ClipRow
  onRequestDelete: () => void
  deletePending: boolean
  onNavigate?: ((entry: ClipListEntry) => void) | null
  /** Viewer dialog close button, level with the title. */
  closeAction?: JSX.Element
  /**
   * The player or image. It fills the left column and sets the sheet's
   * height; the clip's panel runs beside it.
   */
  media: JSX.Element
}) {
  const navigate = useNavigate()
  const viewerId = () => currentSession()?.user.id ?? null

  const openClip = (recommended: ClipRow) => {
    const entry = clipListEntry(recommended)
    if (props.onNavigate) props.onNavigate(entry)
    else navigate(clipPermalink(entry.id, entry.gameId))
  }

  const retryRecommendations = (reset: () => void) => {
    revalidate(getRecommendedClips.keyFor(props.row.id, viewerId()))
    reset()
  }

  return (
    <div class="grid min-h-0 flex-1 lg:grid-cols-[minmax(0,1fr)_var(--clip-modal-sidebar)] lg:grid-rows-[minmax(0,1fr)]">
      <div class="min-w-0 self-center">{props.media}</div>
      {/* The clip's panel: its details, then "More clips", scrolling as one.
          Size containment keeps the panel from setting the sheet's height:
          the media decides it. */}
      <aside class="border-border flex min-h-0 [scrollbar-width:thin] [scrollbar-color:var(--border-strong)_transparent] flex-col overflow-y-auto overscroll-contain border-l max-lg:border-t max-lg:border-l-0 lg:[contain:size]">
        <div class="border-border border-b px-5 pt-4 pb-5">
          <ClipMeta
            clipId={props.row.id}
            status={props.row.status}
            encodeActive={props.row.encodeActive}
            authorId={props.row.authorId}
            title={props.row.title}
            game={clipGameLabel(props.row)}
            gameRef={props.row.gameRef}
            views={formatCount(props.row.viewCount)}
            viewCount={props.row.viewCount}
            postedAt={formatRelativeTime(
              props.row.publishedAt ?? props.row.createdAt,
            )}
            privacy={props.row.privacy}
            description={props.row.description}
            mentions={props.row.mentions ?? []}
            tags={props.row.tags}
            uploader={{
              handle: props.row.authorUsername,
              name: props.row.authorUsername,
              avatar: userAvatar({
                id: props.row.authorId,
                username: props.row.authorUsername,
                image: props.row.authorImage,
              }),
            }}
            canDownload={clipBrowserDownloadActionSupported(props.row)}
            downloadAction={<ClipBrowserDownloadMenuItem row={props.row} />}
            onEdit={() => navigate(`/library/clips/${props.row.id}`)}
            closeAction={props.closeAction}
            onRequestDelete={props.onRequestDelete}
            deletePending={props.deletePending}
          />
        </div>
        <section aria-label={t("More clips")} class="flex flex-col">
          <h2 class="text-foreground px-5 pt-4 pb-3 text-[15px] leading-6 font-semibold">
            {t("More clips")}
          </h2>
          <div class="flex flex-col gap-4 px-5 pb-5">
            <Errored
              fallback={recommendationsErrorView(
                () => clipHref(props.row.gameRef?.slug ?? null, props.row.id),
                retryRecommendations,
              )}
            >
              <Loading
                fallback={
                  <div role="status" aria-label={t("Loading")}>
                    <Spinner class="size-5" />
                  </div>
                }
              >
                <Recommendations
                  clipId={props.row.id}
                  viewerId={viewerId()}
                  onOpen={openClip}
                />
              </Loading>
            </Errored>
          </div>
        </section>
      </aside>
    </div>
  )
}

/**
 * The recommendations' `<Errored>` fallback: signed-out viewers get a sign-in
 * link back to the clip, other failures a retry.
 */
function recommendationsErrorView(
  clipPath: () => string,
  retry: (reset: () => void) => void,
) {
  return (error: () => unknown, reset: () => void) => (
    <Show
      when={isUnauthorized(error())}
      fallback={
        <div class="text-foreground-muted text-sm" role="status">
          <p>{t("Couldn't load recommendations")}</p>
          <Button variant="ghost" size="sm" onClick={() => retry(reset)}>
            {t("Retry")}
          </Button>
        </div>
      }
    >
      <a
        href={`/login?${new URLSearchParams({ redirect: clipPath() }).toString()}`}
        class="text-accent text-sm hover:underline"
      >
        {t("Sign in to see recommendations")}
      </a>
    </Show>
  )
}

function isUnauthorized(error: unknown): boolean {
  return isApiError(error) && error.status === 401
}

function Recommendations(props: {
  clipId: string
  viewerId: string | null
  onOpen: (row: ClipRow) => void
}) {
  const recommendations = createMemo(() =>
    getRecommendedClips(props.clipId, props.viewerId),
  )
  const entries = createMemo(() => recommendations().items.map(clipListEntry))
  return (
    <Show
      when={entries().length > 0}
      fallback={
        <ContentEmptyState
          seed={`recommendations-${props.clipId}-empty`}
          size="sm"
          title={t("No other videos yet")}
        />
      }
    >
      <ClipListProvider
        listKey={`recommendations:${props.clipId}`}
        entries={entries()}
      >
        <For each={entries()} keyed={(entry) => entry.id}>
          {(entry) => (
            <ClipCardTrigger
              row={entry().row}
              metaVariant="compact"
              onOpen={props.onOpen}
            />
          )}
        </For>
      </ClipListProvider>
    </Show>
  )
}
