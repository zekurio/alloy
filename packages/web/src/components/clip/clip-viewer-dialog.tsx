import { type ClipRow, clipThumbnailUrl } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import {
  Dialog,
  DialogClose,
  DialogViewportContent,
} from "@alloy/ui/components/dialog"
import { Spinner } from "@alloy/ui/components/spinner"
import { useMediaQuery } from "@alloy/ui/hooks/use-media-query"
import { useWindowEvent } from "@alloy/ui/hooks/use-window-event"
import { cssVariables } from "@alloy/ui/lib/css-properties"
import { cn } from "@alloy/ui/lib/utils"
import { useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { ChevronLeftIcon, ChevronRightIcon, XIcon } from "lucide-react"
import { useCallback, useEffect, useMemo, useRef, useState } from "react"

import { mediaAspectRatio } from "@/components/clip-editor/media-stage"
import { DeleteClipDialog } from "@/components/routes/library/library-delete-dialog"
import { ownsKeyboardInput } from "@/components/video/video-keyboard"
import { clipGameLabel } from "@/lib/clip-format"
import {
  clipDetailQueryOptions,
  seedClipDetailInCache,
  useClipQuery,
} from "@/lib/clip-queries"
import { recordClipViewBestEffort } from "@/lib/clip-view-tracking"
import { formatRelativeTime } from "@/lib/date-format"
import { formatCount } from "@/lib/number-format"
import { userAvatar } from "@/lib/user-display"

import { ClipDetailsPanel } from "./clip-details-panel"
import {
  clipBrowserDownloadActionSupported,
  ClipBrowserDownloadMenuItem,
} from "./clip-download-button"
import {
  type ClipListEntry,
  setActiveClipList,
  useActiveClipList,
} from "./clip-list-context"
import { ClipMetaActions, ClipSummary } from "./clip-meta"
import { ClipPlayer } from "./clip-player"
import { MobileClipViewerBody } from "./clip-viewer-mobile"
import { useClipRetry } from "./use-clip-retry"
import { useClipViewerDelete } from "./use-clip-viewer-delete"

/**
 * The clip, its row and the list on screen. They outlive `clipId` so the
 * viewer keeps its content, arrows included, while it animates closed.
 */
type ShownClip = {
  clipId: string | null
  row: ClipRow | undefined
  list: ReturnType<typeof useActiveClipList>
}

const NOTHING_SHOWN: ShownClip = { clipId: null, row: undefined, list: null }

interface ClipViewerDialogProps {
  /** Current dialog target. `null` keeps the viewer open. */
  clipId: string | null
  /** How to dismiss — typically clears the search param or navigates back. */
  onClose: () => void
  onNavigate: (entry: ClipListEntry) => void
}

// The viewer's controls that sit on the dimmed backdrop beside the sheet:
// light glass, so they stay findable against any page behind them. h/w
// carry the lg: prefix so they beat the icon-size default (sm:size-8); the
// buttons only render at lg+.
const BACKDROP_BUTTON_CLASS =
  "lg:size-11 rounded-full border-white/25 bg-white/20 text-white shadow-lg backdrop-blur-md hover:border-white/30 hover:bg-white/25 hover:text-white [&_svg]:!size-5"

export function ClipViewerDialog({
  clipId,
  onClose,
  onNavigate,
}: ClipViewerDialogProps) {
  const queryClient = useQueryClient()
  // Use lg breakpoint (1024px) so the mobile player covers the range where
  // the desktop grid/sidebar layout hasn't kicked in yet.
  const isDesktop = useMediaQuery("(min-width: 1024px)")
  const open = clipId !== null
  // The query follows `clipId`, not the held clip, so a clip deleted from the
  // viewer isn't refetched (and found missing) during the close.
  const query = useClipQuery(clipId ?? "")
  const activeList = useActiveClipList()
  const [shown, setShown] = useState<ShownClip>(() => ({
    clipId,
    row: query.data,
    list: activeList,
  }))
  const held: ShownClip = {
    clipId: clipId ?? shown.clipId,
    row: open && query.data !== undefined ? query.data : shown.row,
    // Closing clears the active list a render before `clipId` clears, so a
    // null list while open must not replace the one held for the close.
    list: open && activeList !== null ? activeList : shown.list,
  }
  if (
    held.clipId !== shown.clipId ||
    held.row !== shown.row ||
    held.list !== shown.list
  ) {
    setShown(held)
  }
  const row = open ? query.data : shown.row
  const viewerClipId = held.clipId
  const list = activeList ?? shown.list

  const closeViewer = useCallback(() => {
    setActiveClipList(null)
    onClose()
  }, [onClose])

  const prev = useMemo(() => {
    if (!list || !viewerClipId) return null
    return list.prevOf(viewerClipId)
  }, [list, viewerClipId])
  const next = useMemo(() => {
    if (!list || !viewerClipId) return null
    return list.nextOf(viewerClipId)
  }, [list, viewerClipId])

  const navigateTo = useCallback(
    (entry: ClipListEntry) => {
      seedClipDetail(queryClient, entry)
      onNavigate(entry)
    },
    [onNavigate, queryClient],
  )

  const onKey = useCallback(
    (event: KeyboardEvent) => {
      if (event.defaultPrevented) return
      if (isEditableKeyTarget(event.target)) return
      if (event.key === "ArrowLeft" && prev) {
        event.preventDefault()
        navigateTo(prev)
      } else if (event.key === "ArrowRight" && next) {
        event.preventDefault()
        navigateTo(next)
      }
    },
    [prev, next, navigateTo],
  )
  useWindowEvent("keydown", onKey, true, open)

  useEffect(() => {
    if (!open) return
    const neighbours = [prev, next].filter((entry): entry is ClipListEntry =>
      Boolean(entry),
    )
    for (const entry of neighbours) {
      seedClipDetail(queryClient, entry)
      void queryClient.prefetchQuery(clipDetailQueryOptions(entry.id))
    }
  }, [open, prev, next, queryClient])

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) closeViewer()
      }}
      onOpenChangeComplete={(nextOpen) => {
        if (nextOpen) return
        setShown(NOTHING_SHOWN)
      }}
    >
      {viewerClipId !== null ? (
        row ? (
          !isDesktop ? (
            <MobileClipViewerBody
              row={row}
              onDeleted={closeViewer}
              prev={prev}
              next={next}
              onNavigate={navigateTo}
            />
          ) : (
            <ClipViewerDialogBody
              row={row}
              onDeleted={closeViewer}
              prev={prev}
              next={next}
              onNavigate={navigateTo}
            />
          )
        ) : (
          <ClipViewerDialogFallback />
        )
      ) : null}
    </Dialog>
  )
}

function isEditableKeyTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  const tag = target.tagName
  return ownsKeyboardInput(target) || tag === "BUTTON" || tag === "A"
}

function seedClipDetail(
  queryClient: ReturnType<typeof useQueryClient>,
  entry: ClipListEntry,
) {
  const row = entry.row
  if (!row) return
  seedClipDetailInCache(queryClient, row)
}

interface ClipViewerDialogBodyProps {
  row: ClipRow
  /** Fires after the clip is deleted — used to dismiss the dialog. */
  onDeleted?: () => void
  prev?: ClipListEntry | null
  next?: ClipListEntry | null
  onNavigate: (entry: ClipListEntry) => void
}

function ClipViewerDialogBody({
  row,
  onDeleted,
  prev,
  next,
  onNavigate,
}: ClipViewerDialogBodyProps) {
  const thumbnail = row.thumbKey
    ? clipThumbnailUrl(
        row.id,
        window.location.origin,
        row.thumbVersion ?? undefined,
      )
    : null
  const initialFocusRef = useRef<HTMLDivElement>(null)
  const navigate = useNavigate()
  const deleteFlow = useClipViewerDelete({ row, onDeleted })
  const retry = useClipRetry(row)

  const aspectRatio =
    row.mediaKind === "image" ? mediaAspectRatio(row.width, row.height) : 16 / 9

  return (
    <DialogViewportContent
      initialFocus={initialFocusRef}
      style={cssVariables({
        "--clip-modal-margin-x": "24px",
        "--clip-modal-margin-y": "40px",
        "--clip-modal-nav-gutter": "64px",
        "--clip-modal-sidebar": "clamp(340px, 22vw, 400px)",
        "--clip-modal-header": "72px",
        "--clip-modal-ratio": aspectRatio,
        // The tallest the media can be under the header.
        "--clip-modal-media-height":
          "calc(100dvh - var(--clip-modal-margin-y)*2 - var(--clip-modal-header))",
      })}
      className={cn(
        // Below lg this branch is normally hidden by MobileClipViewerBody, but
        // we keep a sensible fallback in case the breakpoint check disagrees.
        "h-auto max-h-[calc(100dvh-32px)] w-[calc(100dvw-32px)] overflow-visible rounded-xl bg-surface",
        // Theater sheet: as wide as the side arrows leave room for, or as wide
        // as a 16:9 player of the tallest media height plus "More clips",
        // whichever is narrower. Big windows get a big player, and the sheet
        // is only as tall as the player and its details need.
        "lg:h-auto lg:max-h-[calc(100dvh-var(--clip-modal-margin-y)*2)]",
        "lg:w-[min(calc(100dvw-var(--clip-modal-margin-x)*2-var(--clip-modal-nav-gutter)*2),calc(var(--clip-modal-media-height)*16/9+var(--clip-modal-sidebar)))]",
      )}
    >
      <Button
        type="button"
        variant="ghost"
        size="icon"
        onClick={() => {
          if (prev) onNavigate(prev)
        }}
        aria-label={t("Previous clip")}
        disabled={!prev}
        className={cn(
          "absolute top-1/2 right-full z-40 mr-4 -translate-y-1/2",
          BACKDROP_BUTTON_CLASS,
          "disabled:cursor-default disabled:opacity-40",
          "hidden lg:inline-flex",
        )}
      >
        <ChevronLeftIcon />
      </Button>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        onClick={() => {
          if (next) onNavigate(next)
        }}
        aria-label={t("Next clip")}
        disabled={!next}
        className={cn(
          "absolute top-1/2 left-full z-40 ml-4 -translate-y-1/2",
          BACKDROP_BUTTON_CLASS,
          "disabled:cursor-default disabled:opacity-40",
          "hidden lg:inline-flex",
        )}
      >
        <ChevronRightIcon />
      </Button>
      <div className="bg-surface flex h-full min-h-0 flex-col overflow-hidden rounded-xl lg:max-h-[calc(100dvh-var(--clip-modal-margin-y)*2)]">
        {/* The header names the clip: its title over the author, game, views
            and age, with Share and ⋮ on the right, then the sheet's close
            behind a divider so it can't be read as a clip action. */}
        <header className="border-border hidden h-(--clip-modal-header) shrink-0 items-center justify-between gap-4 border-b pr-3 pl-6 lg:flex">
          <ClipSummary
            compact
            className="flex-1"
            title={row.title}
            privacy={row.privacy}
            uploader={{
              handle: row.authorUsername,
              name: row.authorUsername,
              avatar: userAvatar({
                id: row.authorId,
                username: row.authorUsername,
                image: row.authorImage,
              }),
            }}
            game={clipGameLabel(row)}
            gameRef={row.gameRef}
            views={formatCount(row.viewCount)}
            viewCount={row.viewCount}
            postedAt={formatRelativeTime(row.publishedAt ?? row.createdAt)}
          />
          <div className="flex shrink-0 items-center gap-2">
            <ClipMetaActions
              clipId={row.id}
              status={row.status}
              encodeActive={row.encodeActive}
              authorId={row.authorId}
              title={row.title}
              gameRef={row.gameRef}
              privacy={row.privacy}
              onRequestDelete={deleteFlow.openDialog}
              deletePending={deleteFlow.pending}
              onEdit={() => {
                void navigate({
                  to: "/library/clips/$clipId",
                  params: { clipId: row.id },
                })
              }}
              downloadAction={
                clipBrowserDownloadActionSupported(row) ? (
                  <ClipBrowserDownloadMenuItem row={row} />
                ) : undefined
              }
            />
            <span aria-hidden className="bg-border mx-1 h-5 w-px" />
            <DialogClose
              aria-label={t("Close")}
              className="text-foreground-dim hover:bg-surface-raised hover:text-foreground focus-visible:ring-ring grid size-8 shrink-0 place-items-center rounded-full transition-colors focus-visible:ring-2 focus-visible:outline-none"
            >
              <XIcon className="size-4.5" />
            </DialogClose>
          </div>
        </header>
        <ClipDetailsPanel
          key={row.id}
          contextInHeader
          media={
            <div className="relative isolate flex items-center justify-center overflow-hidden bg-black">
              {/* A blurred wash of the clip's own still fills the bands a taller
                  dialog leaves around the video, instead of flat black. */}
              {thumbnail ? (
                <img
                  src={thumbnail}
                  alt=""
                  aria-hidden
                  decoding="async"
                  className="pointer-events-none absolute inset-0 -z-10 size-full scale-125 object-cover opacity-45 blur-3xl"
                />
              ) : null}
              <div
                ref={initialFocusRef}
                tabIndex={-1}
                className={cn(
                  "relative w-full overflow-hidden outline-none",
                  row.mediaKind === "image" &&
                    "lg:h-(--clip-modal-media-height) lg:aspect-auto",
                )}
                style={{ aspectRatio }}
              >
                <ClipPlayer
                  clipId={row.id}
                  playbackContentType={row.playbackContentType}
                  sourceCodecs={row.sourceCodecs}
                  sourceVersion={row.sourceVersion}
                  renditions={row.renditions}
                  durationMs={row.durationMs}
                  thumbnail={thumbnail}
                  thumbnailBlurHash={row.thumbBlurHash}
                  fallbackSeed={row.gameId ?? row.id}
                  status={row.status}
                  encodeProgress={row.encodeProgress}
                  encodeStage={row.encodeStage}
                  encodeTier={row.encodeTier}
                  encodeTierIndex={row.encodeTierIndex}
                  encodeTierCount={row.encodeTierCount}
                  failureReason={row.failureReason}
                  canRetry={retry.canRetry}
                  onRetry={retry.onRetry}
                  retryPending={retry.retryPending}
                  aspectRatio={aspectRatio}
                  maxDisplayHeight={
                    row.mediaKind === "image"
                      ? "var(--clip-modal-media-height)"
                      : "100%"
                  }
                  className="h-full w-full overflow-hidden rounded-lg shadow-[0_30px_90px_-42px_rgba(0,0,0,0.92)] ring-1 ring-white/10 ring-inset lg:rounded-none lg:shadow-none lg:ring-0"
                  onPlayThreshold={() => recordClipViewBestEffort(row.id)}
                  autoPlay
                  enableHorizontalSeekShortcuts={false}
                />
              </div>
            </div>
          }
          row={row}
          onRequestDelete={deleteFlow.openDialog}
          deletePending={deleteFlow.pending}
          onNavigate={onNavigate}
          closeAction={
            // Wide layouts close from the sheet's header instead.
            <DialogClose
              render={
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  className="lg:hidden"
                />
              }
              aria-label={t("Close")}
            >
              <XIcon className="size-4" />
            </DialogClose>
          }
        />
      </div>
      <DeleteClipDialog
        open={deleteFlow.open}
        onOpenChange={deleteFlow.setOpen}
        pending={deleteFlow.pending}
        error={deleteFlow.error}
        title={row.title}
        onConfirm={deleteFlow.confirm}
      />
    </DialogViewportContent>
  )
}

function ClipViewerDialogFallback() {
  return (
    <DialogViewportContent className="grid place-items-center">
      <div className="bg-surface flex h-full w-full flex-col items-center justify-center gap-3">
        <Spinner className="size-5" />
      </div>
    </DialogViewportContent>
  )
}
