import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { createEffect, createMemo, createSignal, For, Show } from "solid-js"

import { Button } from "@/ui/components/button"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { SaveIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import { useSettingsSave } from "./settings-save-context"

const LAYER_CLASS_NAME =
  "col-start-1 row-start-1 min-w-0 transition-[opacity,visibility] duration-[var(--duration-base)] ease-[var(--ease-out)] motion-reduce:transition-none"

interface SaveBanner {
  message: string
  saveState: "idle" | "pending" | "success" | "error"
}

function useSaveBarState(compact: () => boolean) {
  const save = useSettingsSave()
  const visible = () => save.dirty() || save.feedback().state !== "idle"

  // Flash for a moment after each blocked attempt. Deferred so a bump from
  // an earlier dirty episode doesn't flash when the header mounts.
  const [flashing, setFlashing] = createSignal(false)
  createEffect(
    () => save.attention(),
    () => {
      setFlashing(true)
      const timer = window.setTimeout(() => setFlashing(false), 450)
      return () => window.clearTimeout(timer)
    },
    { defer: true },
  )

  const live = (): SaveBanner => {
    const feedback = save.feedback()
    return {
      message:
        feedback.state === "error"
          ? compact()
            ? t("Couldn't save")
            : t("Couldn't save changes")
          : feedback.state === "success"
            ? t("Changes saved.")
            : compact()
              ? t("Unsaved changes")
              : t("You have unsaved changes."),
      saveState: save.saving() ? "pending" : feedback.state,
    }
  }
  // Hold the last banner while it fades out, so "Changes saved." doesn't
  // flip back to the dirty copy on its way out.
  const banner = createMemo<SaveBanner>(
    (held) => (visible() || !held ? live() : held),
    {
      equals: (a, b) => a.message === b.message && a.saveState === b.saveState,
    },
  )

  // The failure's own message, unless it is only the generic fallback the
  // banner already says. Held like the banner, so it doesn't empty while
  // the strip closes.
  const detail = createMemo(() => {
    const feedback = save.feedback()
    return feedback.state === "error" &&
      feedback.message !== t("Couldn't save changes")
      ? feedback.message
      : null
  })
  const heldDetail = createMemo<string | null>(
    (held) => detail() ?? held ?? null,
  )

  return { save, visible, flashing, banner, detail, heldDetail }
}

/** Re-creates its children whenever `key` changes, replaying CSS animations. */
function Keyed(props: { key: number; children: () => JSX.Element }) {
  return <For each={[props.key]}>{() => props.children()}</For>
}

/**
 * A settings section's title bar, which turns into the Cancel/Save banner
 * while any registered form has unsaved edits. Title and banner share one
 * grid cell and crossfade, so the panel below never moves. When a close or
 * tab switch gets blocked, the bar flashes and shakes.
 *
 * The banner only ever holds a short status. A failed save's own message can
 * be any length, so it opens in a strip under the header instead of being
 * cut off beside the buttons.
 */
export function SettingsSaveHeader(props: {
  class?: string
  /** Layout of the title row passed as `children`. */
  titleClassName?: string
  bannerClassName?: string
  /** Phone layout: shorter copy, so it fits beside Cancel and Save. */
  compact?: boolean
  children?: JSX.Element
}) {
  const compact = () => props.compact ?? false
  const { save, visible, flashing, banner, detail, heldDetail } =
    useSaveBarState(compact)

  return (
    <>
      <header
        class={cn(
          "grid shrink-0 items-center border-b",
          "transition-[background-color,border-color,color] duration-[var(--duration-base)] ease-[var(--ease-out)] motion-reduce:transition-none",
          flashing()
            ? "border-danger bg-danger text-white"
            : "border-border bg-background",
          props.class,
        )}
      >
        <div
          inert={visible()}
          class={cn(
            LAYER_CLASS_NAME,
            props.titleClassName,
            visible() && "invisible opacity-0",
          )}
        >
          {props.children}
        </div>
        <div
          inert={!visible()}
          class={cn(
            LAYER_CLASS_NAME,
            props.bannerClassName,
            !visible() && "invisible opacity-0",
          )}
        >
          {/* Keyed by attempt so repeated blocked closes replay the shake. */}
          <Keyed key={save.attention()}>
            {() => (
              <div
                class={cn(
                  "flex min-w-0 items-center gap-3",
                  flashing() && "animate-attention-shake",
                )}
              >
                <p
                  role="status"
                  class={cn(
                    "line-clamp-2 min-w-0 flex-1 text-sm leading-snug font-medium",
                    !flashing() && "text-foreground",
                  )}
                >
                  {banner().message}
                </p>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={save.saving()}
                  class={cn(flashing() && "text-white hover:text-white")}
                  onClick={() => save.discardAll()}
                >
                  {t("Cancel")}
                </Button>
                <FeedbackButton
                  type="button"
                  variant="primary"
                  size="sm"
                  state={banner().saveState}
                  pendingLabel={t("Saving…")}
                  successLabel={t("Saved")}
                  // The error icon already says it failed; a wide "Try again"
                  // would leave a phone's status no room.
                  errorLabel={compact() ? t("Save") : t("Try again")}
                  disabled={
                    save.saving() ||
                    !save.valid() ||
                    banner().saveState === "success"
                  }
                  onClick={() => void save.saveAll()}
                >
                  <SaveIcon />
                  {t("Save")}
                </FeedbackButton>
              </div>
            )}
          </Keyed>
        </div>
      </header>
      {/* Opens by easing its row from 0fr to 1fr, so it slides down rather
          than snapping the panel below out of the way. */}
      <div
        inert={detail() === null}
        class={cn(
          "grid shrink-0 transition-[grid-template-rows] duration-[var(--duration-base)] ease-[var(--ease-out)] motion-reduce:transition-none",
          detail() === null ? "grid-rows-[0fr]" : "grid-rows-[1fr]",
        )}
      >
        <div class="min-h-0 overflow-hidden">
          <p
            role="alert"
            class={cn(
              "border-destructive/30 bg-danger-soft text-destructive border-b py-2.5 text-sm leading-snug",
              compact() ? "px-4" : "px-10",
            )}
          >
            {heldDetail()}
          </p>
        </div>
      </div>
    </>
  )
}

/**
 * The wide layout's save footer. It rises under a section once one of its
 * forms has edits, offering Cancel and Save, and flashes when a close gets
 * blocked.
 */
export function SettingsSaveFooter(props: { class?: string }) {
  const { save, visible, flashing, banner, detail, heldDetail } =
    useSaveBarState(() => false)

  // Nothing pending, nothing to show: the footer only appears with edits.
  return (
    <Show when={save.formCount() > 0 && visible()}>
      <footer
        class={cn(
          "shrink-0 border-t",
          "transition-[background-color,border-color,color] duration-[var(--duration-base)] ease-[var(--ease-out)] motion-reduce:transition-none",
          flashing() ? "border-danger bg-danger text-white" : "border-border",
          props.class,
        )}
      >
        <Show when={detail() !== null || heldDetail() !== null}>
          <p
            role="alert"
            hidden={detail() === null}
            class="border-destructive/30 bg-danger-soft text-destructive border-b px-10 py-2.5 text-sm leading-snug"
          >
            {heldDetail()}
          </p>
        </Show>
        <Keyed key={save.attention()}>
          {() => (
            <div
              class={cn(
                "flex min-h-14 min-w-0 items-center gap-3 px-10 py-3",
                flashing() && "animate-attention-shake",
              )}
            >
              <p
                role="status"
                class={cn(
                  "min-w-0 flex-1 truncate text-sm leading-5 font-medium",
                  !flashing() && "text-foreground",
                )}
              >
                {banner().message}
              </p>
              <Button
                type="button"
                variant="ghost"
                disabled={save.saving()}
                class={cn(flashing() && "text-white hover:text-white")}
                onClick={() => save.discardAll()}
              >
                {t("Cancel")}
              </Button>
              <FeedbackButton
                type="button"
                variant="primary"
                state={banner().saveState}
                pendingLabel={t("Saving…")}
                successLabel={t("Saved")}
                errorLabel={t("Try again")}
                disabled={
                  save.saving() ||
                  !save.valid() ||
                  banner().saveState === "success"
                }
                onClick={() => void save.saveAll()}
              >
                <SaveIcon />
                {t("Save changes")}
              </FeedbackButton>
            </div>
          )}
        </Keyed>
      </footer>
    </Show>
  )
}
