import { t } from "@alloy/i18n"
import { Show } from "solid-js"

import { formatTrimMs } from "@/lib/media-time"
import { ChevronLeftIcon, ChevronRightIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

/** Arrow-key step for a trim control: 100ms, or a second with Shift. */
export function trimNudgeMs(e: KeyboardEvent): number | null {
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return null
  const stepMs = e.shiftKey ? 1000 : 100
  return e.key === "ArrowLeft" ? -stepMs : stepMs
}

/**
 * Grab bar at one end of the kept range. The `bar` variant is the slim edge
 * of the desktop trim bar; `timeline` is the touch trimmer's chevron bar,
 * which sits just outside the range it frames.
 */
export function TrimHandle(props: {
  edge: "start" | "end"
  valueMs: number
  durationMs: number
  variant: "bar" | "timeline"
  /** The bar is being dragged. */
  active?: boolean
  disabled?: boolean
  onKeyDown: (e: KeyboardEvent) => void
}) {
  const start = () => props.edge === "start"
  return (
    <div
      data-trim-handle={props.edge}
      role="slider"
      aria-label={start() ? t("Trim start") : t("Trim end")}
      aria-valuemin={0}
      aria-valuemax={Math.round(props.durationMs / 1000)}
      aria-valuenow={Math.round(props.valueMs / 1000)}
      aria-valuetext={formatTrimMs(props.valueMs)}
      aria-disabled={props.disabled ? "true" : undefined}
      tabindex={props.disabled ? -1 : 0}
      onKeyDown={(e) => props.onKeyDown(e)}
      class={cn(
        "bg-accent absolute inset-y-0 flex cursor-ew-resize items-center justify-center",
        start() ? "left-0" : "right-0",
        // Widen the hit area beyond the visible grip.
        "after:absolute after:inset-y-0",
        "focus-visible:ring-ring focus-visible:ring-2 focus-visible:outline-none",
        props.variant === "bar"
          ? cn(
              "z-20 w-2.5 after:-inset-x-1.5",
              start() ? "rounded-l-md" : "rounded-r-md",
            )
          : cn(
              "pointer-events-auto z-10 w-4 text-accent-foreground transition-[filter]",
              start()
                ? "rounded-l-md after:-right-1 after:-left-4"
                : "rounded-r-md after:-right-4 after:-left-1",
              props.active && "brightness-125",
            ),
      )}
    >
      <Show
        when={props.variant === "bar"}
        fallback={
          <Show
            when={start()}
            fallback={<ChevronRightIcon class="size-4 stroke-[3]" />}
          >
            <ChevronLeftIcon class="size-4 stroke-[3]" />
          </Show>
        }
      >
        <span class="bg-accent-foreground/80 h-5 w-0.5 rounded-full" />
      </Show>
    </div>
  )
}
