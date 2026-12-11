import { t } from "@alloy/i18n"
import { createSignal, For, onSettled, Show } from "solid-js"

import type { GameIdentifySuggestion, GameRef } from "@/api/schema.gen"
import type { GameIdentificationState } from "@/components/upload/use-game-identification"
import { errorMessage } from "@/lib/error-message"
import { resolveGame } from "@/lib/game-queries"
import { Chip } from "@/ui/components/chip"
import { GameIcon } from "@/ui/components/game-icon"
import { Spinner } from "@/ui/components/spinner"
import { SparklesIcon } from "@/ui/icons"
import { toast } from "@/ui/lib/toast"
import { cn } from "@/ui/lib/utils"

/**
 * The "Detecting game…" line and then the suggested games under the game
 * picker of a new upload. Both use one row of the pill's height, so the
 * form moves by at most that row; pills that don't fit scroll sideways
 * rather than wrap. The sparkles icon leads the row in both states: it
 * marks the pills as suggestions, and it is what moves while detecting.
 */
export function GameIdentificationSuggestions(props: {
  state: GameIdentificationState
  onSelect: (game: GameRef) => void
}) {
  const [resolving, setResolving] = createSignal<string | null>(null)
  let disposed = false
  onSettled(() => () => {
    disposed = true
  })

  let status: HTMLSpanElement | undefined

  const select = (game: GameRef) => {
    // Picking unmounts the pills; move focus to the game picker's chip, the
    // first chip of the section, as picking from the picker itself does.
    const section = status?.parentElement
    const hadFocus = section?.contains(document.activeElement) ?? false
    props.onSelect(game)
    if (hadFocus) {
      queueMicrotask(() =>
        section?.querySelector<HTMLElement>("[data-slot=chip]")?.focus(),
      )
    }
  }

  const pick = (suggestion: GameIdentifySuggestion) => {
    if (resolving() !== null) return
    if (suggestion.game) {
      select(suggestion.game)
      return
    }
    const match = suggestion.catalogMatch
    if (!match) return
    setResolving(suggestion.slug)
    resolveGame(match.id).then(
      (row) => {
        setResolving(null)
        // The row may arrive after the user chose another game, which
        // unmounts the suggestions; that choice stands.
        if (!disposed) select(row)
      },
      (cause: unknown) => {
        setResolving(null)
        toast.error(errorMessage(cause, t("Couldn't add game")))
      },
    )
  }

  return (
    <>
      <span ref={(el) => (status = el)} role="status" class="sr-only">
        {props.state.identifying ? t("Detecting game…") : ""}
      </span>
      <Show
        when={props.state.identifying || props.state.suggestions.length > 0}
      >
        {/* The padding keeps focus rings clear of the scroll clip; the
            negative margins keep the row as tall as one pill. */}
        <div class="no-scrollbar -m-1 flex h-9 w-[calc(100%+0.5rem)] min-w-0 items-center gap-1.5 overflow-x-auto overflow-y-hidden p-1">
          <SparklesIcon
            class={cn(
              "text-accent size-3.5 shrink-0",
              props.state.identifying && "animate-sparkle",
            )}
          />
          <Show
            when={!props.state.identifying}
            fallback={
              <span
                aria-hidden="true"
                class="animate-text-shimmer min-w-0 truncate text-xs font-medium"
              >
                {t("Detecting game…")}
              </span>
            }
          >
            <For each={props.state.suggestions} keyed={(item) => item.slug}>
              {(suggestion, index) => {
                const name = () =>
                  suggestion().game?.name ??
                  suggestion().catalogMatch?.name ??
                  suggestion().name
                const icon = () =>
                  suggestion().game?.iconUrl ??
                  suggestion().game?.logoUrl ??
                  suggestion().catalogMatch?.iconUrl ??
                  suggestion().catalogMatch?.logoUrl ??
                  null
                const percent = () => Math.round(suggestion().confidence * 100)
                return (
                  <Chip
                    disabled={
                      resolving() !== null && resolving() !== suggestion().slug
                    }
                    aria-busy={
                      resolving() === suggestion().slug ? "true" : undefined
                    }
                    aria-label={t("Suggested game: {name}, {percent}% match", {
                      name: name(),
                      percent: percent(),
                    })}
                    onClick={() => pick(suggestion())}
                    class={cn(
                      "h-7 max-w-44 shrink-0 gap-1.5 pr-2.5 pl-2 text-xs",
                      "border-accent-border bg-accent-soft text-foreground",
                      "hover:border-accent hover:bg-accent-soft",
                      "animate-in fade-in-0 zoom-in-95 slide-in-from-left-2 fill-mode-backwards animation-duration-300",
                    )}
                    style={{ "animation-delay": `${index() * 70}ms` }}
                  >
                    <Show
                      when={resolving() !== suggestion().slug}
                      fallback={
                        <Spinner aria-hidden="true" class="size-4 shrink-0" />
                      }
                    >
                      <GameIcon src={icon()} name={name()} class="size-4" />
                    </Show>
                    <span class="min-w-0 truncate">{name()}</span>
                    <span class="text-foreground-muted shrink-0 tabular-nums">
                      {t("{percent}%", { percent: percent() })}
                    </span>
                  </Chip>
                )
              }}
            </For>
          </Show>
        </div>
      </Show>
    </>
  )
}
