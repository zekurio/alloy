import type { ComponentProps, JSX } from "@solidjs/web"
import { createEffect, For, omit } from "solid-js"

import { Button } from "@/ui/components/button"
import { Spinner } from "@/ui/components/spinner"
import { CheckIcon, CircleAlertIcon } from "@/ui/icons"
import { animateWithMotionTokens } from "@/ui/lib/motion"
import { cn } from "@/ui/lib/utils"

type FeedbackState = "idle" | "pending" | "success" | "error"

const FEEDBACK_STATES: readonly FeedbackState[] = [
  "idle",
  "pending",
  "success",
  "error",
]

type FeedbackButtonProps = Omit<ComponentProps<typeof Button>, "children"> & {
  state?: FeedbackState
  /**
   * The idle label. Every state's label stays mounted, and this one also
   * stands in for the pending placeholder and any missing success or error
   * label, so it can render up to four times. Pass plain content, such as
   * an icon and text: nothing with an id, effects or state.
   */
  children: JSX.Element
  /**
   * Shown beside a spinner while pending. Without one, the spinner covers
   * the idle label, so the button keeps its exact width.
   */
  pendingLabel?: JSX.Element
  successLabel?: JSX.Element
  errorLabel?: JSX.Element
}

/**
 * Keeps short-lived action feedback on the control that initiated it. The
 * caller owns the state so it can reflect a mutation, form submission, or a
 * longer workflow without the button hiding application errors.
 *
 * Every state's label stays mounted and crossfades. Only the active one is
 * laid out, and the button eases between the old and new label's width
 * instead of jumping, so a longer "Saving…" never shoves its neighbours.
 */
function FeedbackButton(props: FeedbackButtonProps) {
  const rest = omit(
    props,
    "state",
    "children",
    "pendingLabel",
    "successLabel",
    "errorLabel",
    "variant",
    "class",
    "disabled",
  )
  const state = () => props.state ?? "idle"
  // A filled button already carries its state in the fill; tinting its icon
  // would fight the label colour.
  const tinted = () =>
    props.variant !== undefined &&
    props.variant !== null &&
    props.variant !== "primary" &&
    props.variant !== "destructive"

  // Called once per layer, so every layer renders its own copy of the
  // caller's children.
  const label = (layerState: FeedbackState): JSX.Element => {
    switch (layerState) {
      case "idle":
        return props.children
      case "pending":
        return props.pendingLabel === undefined ? (
          <>
            <span class="invisible contents">{props.children}</span>
            <Spinner class="absolute inset-0 m-auto" />
          </>
        ) : (
          <>
            <Spinner />
            {props.pendingLabel}
          </>
        )
      case "success":
        return (
          <>
            <CheckIcon class={tinted() ? "text-success" : undefined} />
            {props.successLabel ?? props.children}
          </>
        )
      case "error":
        return (
          <>
            <CircleAlertIcon
              class={tinted() ? "text-destructive" : undefined}
            />
            {props.errorLabel ?? props.children}
          </>
        )
    }
  }

  let layers: HTMLSpanElement | undefined
  let resize: Animation | null = null
  createEffect(state, (current, previous) => {
    if (!layers || previous === undefined || previous === current) return
    // offsetWidth is the layout width, so an ancestor's open animation
    // scaling the button can't skew it. A resize still running starts the
    // next one from wherever it got to.
    const running = resize?.playState === "running"
    const from = running
      ? layers.offsetWidth
      : layerWidth(layers, FEEDBACK_STATES.indexOf(previous))
    resize?.cancel()
    resize = null
    const to = layerWidth(layers, FEEDBACK_STATES.indexOf(current))
    // A hidden button measures 0; there is nothing to ease.
    if (!from || !to || from === to) return
    resize = animateWithMotionTokens(layers, {
      width: [`${from}px`, `${to}px`],
    })
  })

  return (
    <Button
      data-feedback-state={state()}
      aria-live="polite"
      variant={props.variant}
      class={cn(
        "overflow-hidden",
        (state() === "pending" || state() === "success") &&
          "disabled:opacity-100",
        props.class,
      )}
      disabled={
        props.disabled || state() === "pending" || state() === "success"
      }
      {...rest}
    >
      <span
        ref={(element) => (layers = element)}
        class="relative inline-flex justify-center"
      >
        <For each={FEEDBACK_STATES}>
          {(layerState) => (
            <span
              aria-hidden={layerState !== state() ? "true" : undefined}
              class={cn(
                "inline-flex items-center justify-center gap-2",
                "transition-[opacity,visibility] duration-[var(--duration-fast)] ease-[var(--ease-out)] motion-reduce:transition-none",
                layerState === state()
                  ? "relative"
                  : "invisible absolute top-1/2 left-1/2 w-max -translate-x-1/2 -translate-y-1/2 opacity-0",
              )}
            >
              {label(layerState)}
            </span>
          )}
        </For>
      </span>
    </Button>
  )
}

function layerWidth(layers: HTMLElement, index: number): number {
  const layer = layers.children[index]
  return layer instanceof HTMLElement ? layer.offsetWidth : 0
}

export { FeedbackButton }
