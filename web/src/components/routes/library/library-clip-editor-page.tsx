import { useNavigate } from "@solidjs/router"
import {
  createDeferred,
  createMemo,
  createSignal,
  Errored,
  Loading,
  Show,
  type Accessor,
} from "solid-js"

import {
  MIN_TRIM_MS,
  sameTrimRange,
  toPersistedTrimRange,
  type TrimRange,
  useTrimPlayback,
} from "@/components/clip-editor/use-trim-playback"
import { ClipPlayer } from "@/components/clip/clip-player"
import { useClipAccess } from "@/components/clip/use-clip-access"
import { EmptyState } from "@/components/feedback/empty-state"
import { t } from "@/i18n"
import {
  type ClipRow,
  deleteClip,
  getClip,
  seedClipDetailInCache,
  trimClip,
  useClipEncodePolling,
} from "@/lib/clip-queries"
import { errorMessage } from "@/lib/error-message"
import { librarySearchHref } from "@/lib/library-search"
import { AppMain } from "@/ui/components/app-shell"
import { Card } from "@/ui/components/card"
import { LoadingState } from "@/ui/components/loading-state"
import { useMediaQuery } from "@/ui/hooks/use-media-query"
import { VideoOffIcon } from "@/ui/icons"

import {
  ClipEditorDetails,
  useClipRowMetadataDraft,
} from "./library-clip-editor-details"
import {
  ClipEditorStage,
  useClipEditorMedia,
} from "./library-clip-editor-media"
import {
  MobileClipEditor,
  type MobileClipEditorDetails,
} from "./library-clip-editor-mobile"
import { DeleteClipDialog } from "./library-delete-dialog"
import {
  BackToLibraryButton,
  LibraryEditorLeaveGuard,
} from "./library-editor-shared"
import {
  leaveEditorWithoutPrompt,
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
export function LibraryClipEditorPage(props: { clipId: string }) {
  return (
    <Errored
      fallback={
        <AppMain>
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
        </AppMain>
      }
    >
      <Loading
        on={props.clipId}
        fallback={
          <AppMain>
            <LoadingState class="py-16" />
          </AppMain>
        }
      >
        <LibraryClipEditorContent clipId={props.clipId} />
      </Loading>
    </Errored>
  )
}

function LibraryClipEditorContent(props: { clipId: string }) {
  // Deferred: a poll's refetch keeps the clip on screen (and readable from
  // handlers and microtasks) until the fresh row lands.
  const clip = createDeferred(() => getClip(props.clipId))
  // Follows a trim or re-encode until the new media is published.
  useClipEncodePolling(clip)
  // Outside the keyed body, so a processing flip doesn't rebuild the list.
  const navigation = useLibraryEntryNavigation(() => props.clipId)
  const mediaPending = () => clip().status !== "ready"
  const processing = () => mediaPending() || clip().encodeActive
  // Keyed by clip id: edits reset when navigating between clips, but survive
  // background detail refetches. The processing key also resets playback
  // when a newly published server preview takes over or a background
  // re-encode commits replacement media.
  const bodyKey = createMemo(
    () => `${clip().id}:${processing() ? "processing" : "ready"}`,
  )

  return (
    <AppMain class="p-4 md:p-6">
      <Show when={bodyKey()} keyed>
        {(_key) => (
          <ClipEditorBody
            row={clip()}
            processing={processing()}
            mediaPending={mediaPending()}
            prevEntry={navigation.prevEntry()}
            nextEntry={navigation.nextEntry()}
          />
        )}
      </Show>
    </AppMain>
  )
}

function ClipEditorBody(props: {
  row: ClipRow
  processing: boolean
  mediaPending: boolean
  prevEntry: ClipRow | null
  nextEntry: ClipRow | null
}) {
  const row = () => props.row
  const isImage = () => props.row.mediaKind === "image"
  // Matches the app shell's mobile breakpoint (the bottom nav takes over
  // below md), so the touch editor and the mobile chrome appear together.
  const desktopLayout = useMediaQuery("(min-width: 768px)")
  const navigation = {
    prevEntry: () => props.prevEntry,
    nextEntry: () => props.nextEntry,
  }
  const access = useClipAccess(() => props.row.authorId)
  const canTrim = () => access.isOwner() && !props.processing && !isImage()
  const screenshot = useLibraryScreenshotEdit({
    row,
    disabled: () => !access.isOwner() || props.processing || !isImage(),
  })
  // Persisted trim bounds are in the ready server source's timeline.
  const initialTrim = createMemo<TrimRange | undefined>(() =>
    !props.mediaPending &&
    props.row.trimStartMs !== null &&
    props.row.trimEndMs !== null
      ? { startMs: props.row.trimStartMs, endMs: props.row.trimEndMs }
      : undefined,
  )
  const playback = useTrimPlayback({
    // The editor timeline is the uncut source's. durationMs (the cut's
    // length) understates it, so when the source duration is missing the
    // seeded trim must still fit — clamping bounds into the cut's shorter
    // timeline would corrupt them.
    initialDurationMs: () =>
      Math.max(
        props.row.sourceDurationMs ?? props.row.durationMs ?? 0,
        initialTrim()?.endMs ?? 0,
      ),
    initialTrim,
    canTrim,
  })
  const [trimPending, setTrimPending] = createSignal(false)
  const [trimFailure, setTrimFailure] = createSignal<unknown>(null)
  const trimChanged = () =>
    !sameTrimRange(
      toPersistedTrimRange(playback.trim(), playback.trimmed()),
      initialTrim() ?? null,
    )
  const canSaveTrim = () =>
    canTrim() &&
    trimChanged() &&
    playback.rangeMs() >= MIN_TRIM_MS &&
    !trimPending()
  // A ready clip keeps its committed server media during a background
  // re-encode.
  const media = useClipEditorMedia(row, () => props.mediaPending)
  const deleteFlow = useClipDelete({
    row,
    prevEntry: navigation.prevEntry,
    nextEntry: navigation.nextEntry,
  })

  const metadata = useClipRowMetadataDraft(row)
  const mediaDirty = () =>
    isImage() ? screenshot.changed() : canTrim() && trimChanged()
  const hasUnsavedEdits = () => metadata.dirty() || mediaDirty()

  useLibraryEditorShortcuts({
    prevEntry: navigation.prevEntry,
    nextEntry: navigation.nextEntry,
    hasUnsavedEdits,
    onDelete: () => {
      if (access.canManage()) deleteFlow.openDialog()
    },
    togglePlayback: () => playback.togglePlayback(),
  })

  // Resolves true only when the trim was persisted, so callers that leave a
  // trim UI on save (the mobile trim view) can stay put on failure.
  const handleSaveTrim = async (): Promise<boolean> => {
    if (!canSaveTrim()) return false
    playback.player()?.pause()
    const { startMs, endMs } = playback.trim()
    setTrimPending(true)
    setTrimFailure(null)
    try {
      await trimClip(props.row.id, {
        startMs: Math.round(startMs),
        endMs: Math.round(endMs),
      })
      playback.setTrim({ startMs: 0, endMs: 0 })
      playback.setCurrentMs(0)
      return true
    } catch (cause) {
      setTrimFailure(() => cause)
      return false
    } finally {
      setTrimPending(false)
    }
  }

  const details: MobileClipEditorDetails = {
    get canManage() {
      return access.canManage()
    },
    onRequestDelete: () => deleteFlow.openDialog(),
    get deleting() {
      return deleteFlow.pending()
    },
    get canSaveMedia() {
      return isImage() ? screenshot.changed() : canSaveTrim()
    },
    get mediaPending() {
      return isImage() ? screenshot.saving() : trimPending()
    },
    get mediaError() {
      if (isImage()) return screenshot.error()
      const cause = trimFailure()
      return cause ? errorMessage(cause, t("Couldn't trim the clip")) : null
    },
    onSaveMedia: () => (isImage() ? screenshot.save() : handleSaveTrim()),
    metadata,
  }

  return (
    <section class="flex w-full flex-col lg:h-full lg:min-h-0">
      <Show
        when={desktopLayout() || isImage()}
        fallback={
          <MobileClipEditor
            row={props.row}
            media={media}
            playback={playback}
            processing={props.processing}
            canManage={access.canManage()}
            canTrim={canTrim()}
            initialTrim={initialTrim()}
            prevEntry={navigation.prevEntry()}
            nextEntry={navigation.nextEntry()}
            details={details}
          />
        }
      >
        <div class="grid w-full grid-cols-1 items-start gap-6 lg:h-full lg:min-h-0 lg:grid-cols-[minmax(0,1fr)_400px] lg:grid-rows-1 lg:items-stretch">
          <Show
            when={isImage()}
            fallback={
              <ClipEditorStage
                row={props.row}
                media={media}
                playback={playback}
                processing={props.processing}
                canManage={access.canManage()}
                prevEntry={navigation.prevEntry()}
                nextEntry={navigation.nextEntry()}
              />
            }
          >
            <Show
              when={props.row.status === "ready"}
              fallback={
                <ClipPlayer
                  clipId={props.row.id}
                  aspectRatio={
                    props.row.width && props.row.height
                      ? props.row.width / props.row.height
                      : undefined
                  }
                  playbackContentType={props.row.sourceContentType}
                  sourceVersion={props.row.sourceVersion}
                  status={props.row.status}
                  failureReason={props.row.failureReason}
                />
              }
            >
              <Show when={`${props.row.id}:${props.row.sourceVersion}`} keyed>
                {(_source) => (
                  <LibraryScreenshotEditor
                    prevEntry={navigation.prevEntry()}
                    nextEntry={navigation.nextEntry()}
                    state={screenshot}
                    disabled={!access.isOwner() || props.processing}
                  />
                )}
              </Show>
            </Show>
          </Show>

          <Card role="complementary" class="min-w-0 self-stretch lg:min-h-0">
            <ClipEditorDetails
              row={props.row}
              canManage={details.canManage}
              onRequestDelete={details.onRequestDelete}
              deleting={details.deleting}
              canSaveMedia={details.canSaveMedia}
              mediaPending={details.mediaPending}
              mediaError={details.mediaError}
              onSaveMedia={() => void details.onSaveMedia()}
              metadata={metadata}
            />
          </Card>
        </div>
      </Show>

      <DeleteClipDialog
        open={deleteFlow.open()}
        onOpenChange={deleteFlow.setOpen}
        pending={deleteFlow.pending()}
        error={deleteFlow.error()}
        title={props.row.title}
        onConfirm={deleteFlow.confirm}
      />
      <LibraryEditorLeaveGuard hasUnsavedEdits={hasUnsavedEdits()} />
    </section>
  )
}

function useClipDelete(options: {
  row: Accessor<ClipRow>
  prevEntry: Accessor<ClipRow | null>
  nextEntry: Accessor<ClipRow | null>
}) {
  const navigate = useNavigate()
  const navigateToEntry = useNavigateToLibraryEntry()
  const librarySearch = useLibrarySearch()
  const [open, setOpen] = createSignal(false)
  const [pending, setPending] = createSignal(false)
  const [failure, setFailure] = createSignal<unknown>(null)

  const confirm = async () => {
    if (pending()) return
    const clipId = options.row().id
    // The neighbours as the grid had them: the delete drops this clip from
    // the list, after which it has none.
    const fallback = options.nextEntry() ?? options.prevEntry()
    setPending(true)
    setFailure(null)
    try {
      await deleteClip(clipId)
    } catch (cause) {
      setFailure(() => cause)
      return
    } finally {
      setPending(false)
    }
    setOpen(false)
    if (fallback) {
      seedClipDetailInCache(fallback)
      navigateToEntry(fallback, { ignoreBlocker: true })
    } else {
      leaveEditorWithoutPrompt(() =>
        navigate(librarySearchHref("/library", librarySearch()), {
          replace: true,
        }),
      )
    }
  }

  return {
    open,
    setOpen,
    openDialog: () => setOpen(true),
    pending,
    error: () => {
      const cause = failure()
      return cause ? errorMessage(cause, t("Couldn't delete clip")) : null
    },
    confirm: () => void confirm(),
  }
}
