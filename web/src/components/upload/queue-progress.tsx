import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
// The design system's `Progress` has no slot for a track class, the value
// after the track, or an indeterminate sweep, which this bar needs to match
// the legacy markup, so it composes UI SDK's parts directly.
import {
  Progress,
  ProgressIndicator,
  ProgressTrack,
  ProgressValue,
} from "@ui-sdk/solid/progress"
import { Show } from "solid-js"

import type { EncodeStage } from "@/api/schema.gen"
import { useActionFeedback } from "@/lib/use-action-feedback"
import { Button } from "@/ui/components/button"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { MediaPlaceholder } from "@/ui/components/media-placeholder"
import {
  CopyIcon,
  ExternalLinkIcon,
  RefreshCwIcon,
  Trash2Icon,
  XIcon,
} from "@/ui/icons"
import {
  CLIP_MEDIA_CLASS,
  CLIP_MEDIA_VIEWPORT_CLASS,
} from "@/ui/lib/media-frame"
import { cn } from "@/ui/lib/utils"

import { isCompletedQueueStatus, type QueueItem } from "./upload-queue-types"

/**
 * Localized stage label for an encode run, shared by the upload queue
 * mapping, the library cards, the clip editor's processing notice, and the
 * watch-page overlay so every surface reads the same wording. (The header
 * pill deliberately excludes encode runs — processing progress is contextual
 * to the clip and library views.) Tier metadata is only shown for the
 * per-tier encoding stage; everything else collapses to a single verb.
 */
export function encodeStageLabel(input: {
  stage: EncodeStage | null
  tier?: string | null
  tierIndex?: number | null
  tierCount?: number | null
}): string {
  switch (input.stage) {
    case "downloading":
      return t("Downloading")
    case "encoding":
      if (input.tier && input.tierIndex && input.tierCount) {
        return t("Encoding {tier} ({index}/{count})", {
          tier: input.tier,
          index: input.tierIndex,
          count: input.tierCount,
        })
      }
      return t("Encoding")
    case "finalizing":
      return t("Finalizing")
    case "processing":
    default:
      return t("Processing")
  }
}

/** Thin progress bar with an optional right-aligned percentage. */
export function QueueProgressBar(props: {
  value: number
  indeterminate?: boolean
  showPercent?: boolean
  class?: string
  label?: string
  indicatorClassName?: string
}) {
  const clamped = () => Math.max(0, Math.min(100, Math.round(props.value)))
  return (
    <Progress
      value={props.indeterminate ? null : clamped()}
      aria-label={props.label}
      class={cn("flex min-w-0 items-center gap-2", props.class)}
    >
      <ProgressTrack class="bg-foreground/10 relative h-[3px] min-w-0 flex-1 overflow-hidden rounded-full">
        <Show
          when={props.indeterminate}
          fallback={
            <ProgressIndicator
              class={cn(
                "bg-accent h-full rounded-full transition-all duration-300 ease-out",
                props.indicatorClassName,
              )}
            />
          }
        >
          <span
            class={cn(
              "animate-indeterminate bg-accent absolute inset-y-0 left-0 w-1/3 rounded-full",
              props.indicatorClassName,
            )}
          />
        </Show>
      </ProgressTrack>
      <Show when={props.showPercent && !props.indeterminate}>
        <ProgressValue class="text-2xs text-foreground-faint w-8 shrink-0 text-right tabular-nums" />
      </Show>
    </Progress>
  )
}

/**
 * A single upload/download row: thumbnail, title, stage label + progress,
 * and the contextual actions the caller wired onto the item. Used by the
 * global upload pill's popover; library cards use the bare
 * {@link QueueProgressBar} instead because their meta line is space-limited.
 */
export function QueueItemRow(props: { item: QueueItem }) {
  const failed = () => props.item.status === "failed"
  const done = () => isCompletedQueueStatus(props.item.status)
  const inProgress = () => !failed() && !done()
  const showBar = () => inProgress() && props.item.showProgress !== false
  const tone = () => queueItemTone(props.item)
  return (
    <article class="group/row border-border hover:bg-surface-raised/60 relative flex flex-col gap-2 rounded-md border-b px-2 py-2.5 transition-colors last:border-b-0">
      <div class="flex items-center gap-3">
        <QueueThumb item={props.item} />
        <div class="flex min-w-0 flex-1 flex-col gap-1.5 pr-9">
          <div class="text-foreground truncate text-sm leading-tight font-semibold tracking-[var(--tracking-tight)]">
            {props.item.title}
          </div>
          <Show when={props.item.label}>
            <div class="flex min-w-0 items-center gap-1.5 text-xs font-medium">
              <span class={cn("truncate", tone().label)}>
                {props.item.label}
              </span>
              <Show when={showBar() && !props.item.indeterminate}>
                <span
                  class={cn(
                    "shrink-0 font-semibold tabular-nums",
                    tone().label,
                  )}
                >
                  {Math.round(props.item.progress)}%
                </span>
              </Show>
            </div>
          </Show>
          <Show when={failed() && props.item.detail}>
            <div class="text-destructive/90 line-clamp-2 text-xs leading-snug font-medium">
              {props.item.detail}
            </div>
          </Show>
        </div>
        <div class="bg-surface-raised border-border ring-border absolute top-1.5 right-1.5 flex shrink-0 items-center gap-0.5 rounded-md p-0.5 shadow-[0_4px_12px_-4px_rgb(0_0_0_/_0.35)] ring-1">
          <QueueItemActions item={props.item} />
        </div>
      </div>
      <Show when={showBar()}>
        <QueueProgressBar
          value={props.item.progress}
          indeterminate={props.item.indeterminate}
          label={props.item.label ?? props.item.title}
          indicatorClassName={tone().bar}
        />
      </Show>
    </article>
  )
}

function queueItemTone(item: QueueItem) {
  if (item.status === "failed") {
    return { label: "text-destructive", bar: "bg-destructive" }
  }
  if (item.phase === "processing") {
    return { label: "text-warning", bar: "bg-warning" }
  }
  if (isCompletedQueueStatus(item.status)) {
    return { label: "text-success", bar: "bg-success" }
  }
  return { label: "text-accent", bar: "bg-accent" }
}

function QueueThumb(props: { item: QueueItem }) {
  const thumb = () => props.item.thumbUrl ?? props.item.thumbFallbackUrl ?? null
  return (
    <div
      class={cn(
        CLIP_MEDIA_VIEWPORT_CLASS,
        "h-10 w-[calc(2.5rem*16/9)] shrink-0 rounded-sm",
      )}
    >
      <MediaPlaceholder
        seed={props.item.hue}
        blurHash={props.item.thumbBlurHash}
      />
      <Show when={thumb()}>
        {(src) => (
          <img
            src={src()}
            srcset={
              src() === props.item.thumbUrl
                ? (props.item.thumbSrcSet ?? undefined)
                : undefined
            }
            sizes="72px"
            alt=""
            aria-hidden="true"
            class={CLIP_MEDIA_CLASS}
            onLoad={() => props.item.onThumbLoad?.()}
          />
        )}
      </Show>
    </div>
  )
}

function QueueItemActions(props: { item: QueueItem }) {
  const failed = () => props.item.status === "failed"
  const completed = () => isCompletedQueueStatus(props.item.status)
  return (
    <>
      <Show when={props.item.onOpen}>
        {(onOpen) => (
          <QueueIconButton label={t("Open")} onClick={() => onOpen()()}>
            <ExternalLinkIcon />
          </QueueIconButton>
        )}
      </Show>
      <Show when={props.item.onCopyLink}>
        {(onCopy) => <QueueCopyButton onCopy={() => onCopy()()} />}
      </Show>
      <Show when={failed() && props.item.onRetry}>
        <QueueIconButton
          label={t("Retry")}
          onClick={() => props.item.onRetry?.()}
        >
          <RefreshCwIcon />
        </QueueIconButton>
      </Show>
      <Show when={props.item.onCancel && !failed() && !completed()}>
        <QueueIconButton
          label={t("Cancel")}
          onClick={() => props.item.onCancel?.()}
        >
          <XIcon />
        </QueueIconButton>
      </Show>
      <Show when={props.item.onDismiss}>
        {(onDismiss) => (
          <QueueIconButton
            label={t("Remove from queue")}
            onClick={() => onDismiss()()}
            destructive
          >
            <Trash2Icon />
          </QueueIconButton>
        )}
      </Show>
    </>
  )
}

function QueueCopyButton(props: { onCopy: () => Promise<void> }) {
  const feedback = useActionFeedback()
  const label = () => {
    const current = feedback.feedback()
    if (current.state === "success") return t("Copied")
    if (current.state === "error") return current.message
    return t("Copy link")
  }
  return (
    <FeedbackButton
      type="button"
      variant="ghost"
      size="icon-sm"
      state={feedback.feedback().state}
      pendingLabel={<span class="sr-only">{t("Copying…")}</span>}
      successLabel={<span class="sr-only">{t("Copied")}</span>}
      errorLabel={<span class="sr-only">{t("Try again")}</span>}
      aria-label={label()}
      title={label()}
      onClick={() => void feedback.run(props.onCopy, t("Couldn't copy link"))}
      class="text-foreground-muted hover:text-foreground size-7"
    >
      <CopyIcon />
    </FeedbackButton>
  )
}

function QueueIconButton(props: {
  label: string
  onClick: () => void
  children: JSX.Element
  destructive?: boolean
}) {
  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label={props.label}
      title={props.label}
      onClick={() => props.onClick()}
      class={cn(
        "text-foreground-muted size-7",
        props.destructive ? "hover:text-destructive" : "hover:text-foreground",
      )}
    >
      {props.children}
    </Button>
  )
}
