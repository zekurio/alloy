import type { ClipRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { AppMain } from "@alloy/ui/components/app-shell"
import { Card } from "@alloy/ui/components/card"
import { LoadingState } from "@alloy/ui/components/loading-state"
import { useMediaQuery } from "@alloy/ui/hooks/use-media-query"
import { useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { VideoOffIcon } from "lucide-react"
import { useCallback, useState } from "react"

import {
  MIN_TRIM_MS,
  sameTrimRange,
  toPersistedTrimRange,
  useTrimPlayback,
} from "@/components/clip-editor/use-trim-playback"
import { ClipPlayer } from "@/components/clip/clip-player"
import { useClipAccess } from "@/components/clip/use-clip-access"
import { EmptyState } from "@/components/feedback/empty-state"
import {
  seedClipDetailInCache,
  useClipQuery,
  useDeleteClipMutation,
  useTrimClipMutation,
} from "@/lib/clip-queries"
import { errorMessage } from "@/lib/error-message"

import {
  ClipEditorDetails,
  useClipRowMetadataDraft,
} from "./library-clip-editor-details"
import {
  ClipEditorStage,
  useClipEditorMedia,
} from "./library-clip-editor-media"
import { MobileClipEditor } from "./library-clip-editor-mobile"
import { DeleteClipDialog } from "./library-delete-dialog"
import {
  BackToLibraryButton,
  LibraryEditorLeaveGuard,
} from "./library-editor-shared"
import {
  useLibraryEditorShortcuts,
  useLibraryEntryNavigation,
  useLibrarySearch,
  useNavigateToLibraryEntry,
} from "./library-entry-navigation"
import {
  LibraryScreenshotEditor,
  useLibraryScreenshotEdit,
} from "./library-screenshot-editor"

/**
 * Edit view for an uploaded clip: the stage and trimmer on the left, and a
 * details sheet on the right. Saving the trim cuts the clip's media on the
 * server and reprocesses it in place.
 */
export function LibraryClipEditorPage({ clipId }: { clipId: string }) {
  const query = useClipQuery(clipId, { keepPreviousData: false })
  const row = query.data?.id === clipId ? query.data : undefined

  if (!row) {
    return (
      <AppMain>
        {query.isError ? (
          <EmptyState
            icon={VideoOffIcon}
            size="lg"
            fill
            title={t("Clip not found")}
            hint={t(
              "It may have been deleted, or you may not have access to it.",
            )}
            action={<BackToLibraryButton />}
          />
        ) : (
          <LoadingState className="py-16" />
        )}
      </AppMain>
    )
  }

  const mediaPending = row.status !== "ready"
  const processing = mediaPending || row.encodeActive

  return (
    <AppMain className="p-4 md:p-6">
      {/* Keyed by clip id: edits reset when navigating between clips, but
          survive background detail refetches. The processing key also resets
          playback when a newly published server preview takes over or a
          background re-encode commits replacement media. */}
      <ClipEditorBody
        key={`${row.id}:${processing ? "processing" : "ready"}`}
        row={row}
        processing={processing}
        mediaPending={mediaPending}
      />
    </AppMain>
  )
}

function ClipEditorBody({
  row,
  processing,
  mediaPending,
}: {
  row: ClipRow
  processing: boolean
  mediaPending: boolean
}) {
  // Matches the app shell's mobile breakpoint (the bottom nav takes over
  // below md), so the touch editor and the mobile chrome appear together.
  const desktopLayout = useMediaQuery("(min-width: 768px)")
  const { prevEntry, nextEntry } = useLibraryEntryNavigation(row.id)
  const { canManage, isOwner } = useClipAccess(row.authorId)
  const canTrim = isOwner && !processing && row.mediaKind !== "image"
  const screenshot = useLibraryScreenshotEdit({
    row,
    disabled: !isOwner || processing || row.mediaKind !== "image",
  })
  // Persisted trim bounds are in the ready server source's timeline.
  const initialTrim =
    !mediaPending && row.trimStartMs !== null && row.trimEndMs !== null
      ? { startMs: row.trimStartMs, endMs: row.trimEndMs }
      : undefined
  const playback = useTrimPlayback({
    // The editor timeline is the uncut source's. durationMs (the cut's
    // length) understates it, so when the source duration is missing the
    // seeded trim must still fit — clamping bounds into the cut's shorter
    // timeline would corrupt them.
    initialDurationMs: Math.max(
      row.sourceDurationMs ?? row.durationMs ?? 0,
      initialTrim?.endMs ?? 0,
    ),
    initialTrim,
    canTrim,
  })
  const { playerRef, trim, trimmed, rangeMs } = playback
  const trimMutation = useTrimClipMutation()
  const trimChanged = !sameTrimRange(
    toPersistedTrimRange(trim, trimmed),
    initialTrim ?? null,
  )
  const canSaveTrim =
    canTrim && trimChanged && rangeMs >= MIN_TRIM_MS && !trimMutation.isPending
  // A ready clip keeps its committed server media during a background
  // re-encode.
  const media = useClipEditorMedia(row, mediaPending)
  const deleteFlow = useClipDelete({ row, prevEntry, nextEntry })

  const metadata = useClipRowMetadataDraft(row)
  const mediaDirty =
    row.mediaKind === "image" ? screenshot.changed : canTrim && trimChanged
  const hasUnsavedEdits = metadata.dirty || mediaDirty

  useLibraryEditorShortcuts({
    prevEntry,
    nextEntry,
    hasUnsavedEdits,
    onDelete: () => {
      if (canManage) deleteFlow.openDialog()
    },
    togglePlayback: playback.togglePlayback,
  })

  // Resolves true only when the trim was persisted, so callers that leave a
  // trim UI on save (the mobile trim view) can stay put on failure.
  const handleSaveTrim = () => {
    if (!canSaveTrim) return Promise.resolve(false)
    playerRef.current?.pause()
    return trimMutation
      .mutateAsync({
        clipId: row.id,
        startMs: Math.round(trim.startMs),
        endMs: Math.round(trim.endMs),
      })
      .then(() => {
        playback.setTrim({ startMs: 0, endMs: 0 })
        playback.setCurrentMs(0)
        return true
      })
      .catch(() => false)
  }

  const details = {
    canManage,
    onRequestDelete: deleteFlow.openDialog,
    deleting: deleteFlow.pending,
    canSaveMedia: row.mediaKind === "image" ? screenshot.changed : canSaveTrim,
    mediaPending:
      row.mediaKind === "image" ? screenshot.saving : trimMutation.isPending,
    mediaError:
      row.mediaKind === "image"
        ? screenshot.error
        : trimMutation.error
          ? errorMessage(trimMutation.error, t("Couldn't trim the clip"))
          : null,
    onSaveMedia: row.mediaKind === "image" ? screenshot.save : handleSaveTrim,
    metadata,
  }

  return (
    <section className="flex w-full flex-col lg:h-full lg:min-h-0">
      {desktopLayout || row.mediaKind === "image" ? (
        <div className="grid w-full grid-cols-1 items-start gap-6 lg:h-full lg:min-h-0 lg:grid-cols-[minmax(0,1fr)_400px] lg:grid-rows-1 lg:items-stretch">
          {row.mediaKind === "image" ? (
            row.status === "ready" ? (
              <LibraryScreenshotEditor
                key={`${row.id}:${row.sourceVersion}`}
                state={screenshot}
                disabled={!isOwner || processing}
              />
            ) : (
              <ClipPlayer
                clipId={row.id}
                aspectRatio={
                  row.mediaKind === "image" && row.width && row.height
                    ? row.width / row.height
                    : undefined
                }
                playbackContentType={row.sourceContentType}
                sourceVersion={row.sourceVersion}
                status={row.status}
                failureReason={row.failureReason}
              />
            )
          ) : (
            <ClipEditorStage
              row={row}
              media={media}
              playback={playback}
              processing={processing}
              canManage={canManage}
              prevEntry={prevEntry}
              nextEntry={nextEntry}
            />
          )}

          <Card
            tone="surface"
            role="complementary"
            className="min-w-0 self-stretch lg:min-h-0"
          >
            <ClipEditorDetails row={row} {...details} />
          </Card>
        </div>
      ) : (
        <MobileClipEditor
          row={row}
          media={media}
          playback={playback}
          processing={processing}
          canManage={canManage}
          canTrim={canTrim}
          initialTrim={initialTrim}
          prevEntry={prevEntry}
          nextEntry={nextEntry}
          details={details}
        />
      )}

      <DeleteClipDialog
        open={deleteFlow.open}
        onOpenChange={deleteFlow.setOpen}
        pending={deleteFlow.pending}
        error={deleteFlow.error}
        title={row.title}
        onConfirm={deleteFlow.confirm}
      />
      <LibraryEditorLeaveGuard hasUnsavedEdits={hasUnsavedEdits} />
    </section>
  )
}

function useClipDelete({
  row,
  prevEntry,
  nextEntry,
}: {
  row: ClipRow
  prevEntry: ClipRow | null
  nextEntry: ClipRow | null
}) {
  const navigate = useNavigate()
  const navigateToEntry = useNavigateToLibraryEntry()
  const librarySearch = useLibrarySearch()
  const queryClient = useQueryClient()
  const deleteMutation = useDeleteClipMutation()
  const [open, setOpen] = useState(false)

  const confirm = useCallback(() => {
    deleteMutation.mutate(
      { clipId: row.id },
      {
        onSuccess: () => {
          setOpen(false)
          const fallback = nextEntry ?? prevEntry
          if (fallback) {
            seedClipDetailInCache(queryClient, fallback)
            navigateToEntry(fallback, { ignoreBlocker: true })
          } else {
            void navigate({
              to: "/library",
              search: librarySearch,
              replace: true,
              ignoreBlocker: true,
            })
          }
        },
      },
    )
  }, [
    deleteMutation,
    librarySearch,
    navigate,
    navigateToEntry,
    nextEntry,
    prevEntry,
    queryClient,
    row.id,
  ])

  return {
    open,
    setOpen,
    openDialog: useCallback(() => setOpen(true), []),
    pending: deleteMutation.isPending,
    error: deleteMutation.error
      ? errorMessage(deleteMutation.error, t("Couldn't delete clip"))
      : null,
    confirm,
  }
}
