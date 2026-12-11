import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { createEffect, createSignal, Show } from "solid-js"

import type { GameRef, UserSummary } from "@/api/schema.gen"
import { GameCombobox } from "@/components/game/game-combobox"
import type { GameIdentificationState } from "@/components/upload/use-game-identification"
import { CLIP_DESCRIPTION_MAX, CLIP_TITLE_MAX } from "@/lib/clip-fields"
import { Chip } from "@/ui/components/chip"
import { GameIcon } from "@/ui/components/game-icon"
import { Textarea } from "@/ui/components/textarea"
import { ChevronRightIcon, Gamepad2Icon, PencilIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import {
  HashtagPicker,
  PeoplePicker,
  useOutsideDismiss,
} from "./clip-metadata-pickers"
import { GameIdentificationSuggestions } from "./game-identification-suggestions"

const INLINE_PICKER_INPUT_CLASS = cn(
  // Same shape, padding and type as the display Chip, so opening the picker
  // swaps the label for a caret without the control changing size or weight.
  "h-8! rounded-full border-border bg-surface text-sm leading-4 font-medium sm:h-8!",
  "[&_[data-slot=input-group-addon]]:py-0",
  "[&_[data-slot=input-group-addon][data-align=inline-start]]:pl-3",
  // UI SDK keeps the input's own `data-slot="combobox-input"` (legacy:
  // `input-group-control`).
  "[&_[data-slot=combobox-input]]:text-sm",
  "[&_[data-slot=combobox-input]]:leading-4",
  "[&_[data-slot=combobox-input]]:font-medium",
  // Center the input's line box with flex like the display chip's text span.
  // A stretched (h-full) native input centers text by font ascent/descent,
  // which Chromium rounds differently from the chip's line-box centering,
  // so the game name jumps a pixel when the picker opens.
  "[&_[data-slot=combobox-input]]:h-auto",
  "[&_[data-slot=combobox-input]]:pl-2!",
  "[&_[data-slot=combobox-input]]:placeholder:text-foreground-muted",
  "[&_svg:not([class*='size-'])]:size-4",
)

interface ClipMetadataEditorProps {
  title: string
  onTitleChange: (value: string) => void
  description: string
  onDescriptionChange: (value: string) => void
  game: GameRef | null
  onGameChange: (game: GameRef | null) => void
  mentions: UserSummary[]
  onMentionsChange: (mentions: UserSummary[]) => void
  /** Bare hashtags ("ace", "ranked"). Omit to hide the Hashtags row. */
  tags?: string[]
  onTagsChange?: (tags: string[]) => void
  disabled?: boolean
  /** Surface validation after a submit attempt. */
  titleInvalid?: boolean
  gameInvalid?: boolean
  autoFocusGame?: boolean
  /** Suggestions for a new upload, shown under the picker while no game is set. */
  gameIdentification?: GameIdentificationState
}

export function ClipMetadataEditor(props: ClipMetadataEditorProps) {
  const disabled = () => props.disabled ?? false
  const titleInvalid = () => props.titleInvalid ?? false

  return (
    <div class="flex min-w-0 flex-col gap-5">
      <div class="group relative min-w-0">
        <input
          value={props.title}
          onInput={(e) => props.onTitleChange(e.currentTarget.value)}
          maxlength={CLIP_TITLE_MAX}
          disabled={disabled()}
          placeholder={t("Untitled")}
          aria-label={t("Title")}
          aria-invalid={titleInvalid() ? "true" : undefined}
          class={cn(
            "w-full border-b border-transparent bg-transparent pb-1.5 pr-7 text-lg font-semibold text-foreground",
            "outline-none transition-colors placeholder:text-foreground-faint",
            "focus-visible:border-border-strong",
            titleInvalid() &&
              "border-destructive placeholder:text-destructive/60 focus-visible:border-destructive",
            disabled() && "opacity-60",
          )}
        />
        <Show when={!disabled()}>
          <PencilIcon
            aria-hidden="true"
            class="text-foreground-faint pointer-events-none absolute top-0.5 right-0 size-4! shrink-0 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100"
          />
        </Show>
      </div>

      <div class="group relative min-w-0">
        <Textarea
          value={props.description}
          onInput={(e) => props.onDescriptionChange(e.currentTarget.value)}
          maxlength={CLIP_DESCRIPTION_MAX}
          disabled={disabled()}
          rows={2}
          placeholder={t("Add a description…")}
          class={cn(
            // Integer line height: a fractional one (22.75px) pushes the
            // pickers below onto a half pixel, where Chromium rounds input
            // text and chip text differently and the label jumps on edit.
            "min-h-0 resize-none rounded-none border-0 bg-transparent px-0 py-0 pr-7 text-sm leading-6",
            "hover:border-0 hover:bg-transparent focus-visible:border-0 focus-visible:bg-transparent focus-visible:ring-0",
          )}
        />
        <Show when={!disabled()}>
          <PencilIcon
            aria-hidden="true"
            class="text-foreground-faint pointer-events-none absolute top-0 right-0 size-4! shrink-0 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100"
          />
        </Show>
      </div>

      <ClipMetadataSection label={t("Game")}>
        <GamePickerChip
          value={props.game}
          onChange={props.onGameChange}
          disabled={disabled()}
          invalid={props.gameInvalid ?? false}
          promptOnMount={props.autoFocusGame ?? false}
        />
        <Show
          when={!props.game && !disabled() ? props.gameIdentification : null}
        >
          {(identification) => (
            <GameIdentificationSuggestions
              state={identification()}
              onSelect={props.onGameChange}
            />
          )}
        </Show>
      </ClipMetadataSection>

      <ClipMetadataSection label={t("People")}>
        <PeoplePicker
          value={props.mentions}
          onChange={props.onMentionsChange}
          disabled={disabled()}
        />
      </ClipMetadataSection>

      <Show
        when={
          props.tags !== undefined && props.onTagsChange
            ? { tags: props.tags, onChange: props.onTagsChange }
            : null
        }
      >
        {(hashtags) => (
          <ClipMetadataSection label={t("Hashtags")}>
            <HashtagPicker
              value={hashtags().tags}
              onChange={hashtags().onChange}
              disabled={disabled()}
            />
          </ClipMetadataSection>
        )}
      </Show>
    </div>
  )
}

export function ClipMetadataSection(props: {
  label: string
  children: JSX.Element
}) {
  return (
    <div class="flex flex-col gap-2">
      <span class="text-foreground-muted text-xs font-semibold">
        {props.label}
      </span>
      <div class="flex flex-wrap items-center gap-1.5">{props.children}</div>
    </div>
  )
}

function GamePickerChip(props: {
  value: GameRef | null
  onChange: (game: GameRef | null) => void
  disabled: boolean
  invalid: boolean
  promptOnMount: boolean
}) {
  const [editing, setEditing] = createSignal(false)
  // A prompted editor opens the picker once, the first time the game is empty
  // and editing is allowed.
  let prompted = false
  createEffect(
    () => props.promptOnMount && !props.disabled && !props.value,
    (prompt) => {
      if (!prompt || prompted) return
      prompted = true
      setEditing(true)
    },
  )
  let root: HTMLDivElement | undefined

  useOutsideDismiss(
    () => root,
    editing,
    () => setEditing(false),
    (target) => target.closest("[data-slot=combobox-content]") !== null,
  )

  return (
    <div ref={(el) => (root = el)} class="w-56 max-w-full">
      <Show
        when={editing()}
        fallback={
          <Chip
            disabled={props.disabled}
            data-active={props.value ? "true" : undefined}
            onClick={() => setEditing(true)}
            class={cn(
              "flex w-full max-w-full justify-start",
              props.invalid &&
                !props.value &&
                "border-destructive text-destructive hover:border-destructive hover:text-destructive",
            )}
          >
            <Show
              when={props.value}
              fallback={
                <>
                  <Gamepad2Icon />
                  <span class="min-w-0 flex-1 truncate text-left">
                    {t("Add game")}
                  </span>
                </>
              }
            >
              {(game) => (
                <>
                  <GameIcon
                    src={game().iconUrl ?? game().logoUrl}
                    name={game().name}
                  />
                  <span class="min-w-0 flex-1 truncate text-left">
                    {game().name}
                  </span>
                </>
              )}
            </Show>
            <ChevronRightIcon class="text-foreground-faint" />
          </Chip>
        }
      >
        <GameCombobox
          value={props.value}
          onChange={(next) => {
            if (!next) return
            props.onChange(next)
            setEditing(false)
            // The combobox unmounts; keep focus on the chip that replaces it.
            queueMicrotask(() => root?.querySelector("button")?.focus())
          }}
          disabled={props.disabled}
          invalid={props.invalid && !props.value}
          placeholder={t("Search game...")}
          allowClear={false}
          focusOnMount
          class="w-full"
          inputClassName={INLINE_PICKER_INPUT_CLASS}
        />
      </Show>
    </div>
  )
}
