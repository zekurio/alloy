import type { GameRow, UserSearchResult } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Chip } from "@alloy/ui/components/chip"
import { GameIcon } from "@alloy/ui/components/game-icon"
import { Textarea } from "@alloy/ui/components/textarea"
import { cn } from "@alloy/ui/lib/utils"
import { ChevronRightIcon, Gamepad2Icon, PencilIcon } from "lucide-react"
import { useRef, useState } from "react"
import type { ReactNode } from "react"

import { GameCombobox } from "@/components/game/game-combobox"
import { CLIP_DESCRIPTION_MAX, CLIP_TITLE_MAX } from "@/lib/clip-fields"

import {
  HashtagPicker,
  PeoplePicker,
  useOutsideDismiss,
} from "./clip-metadata-pickers"

const INLINE_PICKER_INPUT_CLASS = cn(
  // Same shape, padding and type as the display Chip, so opening the picker
  // swaps the label for a caret without the control changing size or weight.
  "h-8! rounded-full border-border bg-surface text-sm leading-4 font-medium sm:h-8!",
  "[&_[data-slot=input-group-addon]]:py-0",
  "[&_[data-slot=input-group-addon][data-align=inline-start]]:pl-3",
  "[&_[data-slot=input-group-control]]:text-sm",
  "[&_[data-slot=input-group-control]]:leading-4",
  "[&_[data-slot=input-group-control]]:font-medium",
  // Center the input's line box with flex like the display chip's text span.
  // A stretched (h-full) native input centers text by font ascent/descent,
  // which Chromium rounds differently from the chip's line-box centering,
  // so the game name jumps a pixel when the picker opens.
  "[&_[data-slot=input-group-control]]:h-auto",
  "[&_[data-slot=input-group-control]]:pl-2!",
  "[&_[data-slot=input-group-control]]:placeholder:text-foreground-muted",
  "[&_svg:not([class*='size-'])]:size-4",
)

interface ClipMetadataEditorProps {
  title: string
  onTitleChange: (value: string) => void
  description: string
  onDescriptionChange: (value: string) => void
  game: GameRow | null
  onGameChange: (game: GameRow | null) => void
  mentions: UserSearchResult[]
  onMentionsChange: (mentions: UserSearchResult[]) => void
  /** Bare hashtags ("ace", "ranked"). Omit to hide the Hashtags row. */
  tags?: string[]
  onTagsChange?: (tags: string[]) => void
  disabled?: boolean
  /** Surface validation after a submit attempt. */
  titleInvalid?: boolean
  gameInvalid?: boolean
  autoFocusGame?: boolean
}

export function ClipMetadataEditor({
  title,
  onTitleChange,
  description,
  onDescriptionChange,
  game,
  onGameChange,
  mentions,
  onMentionsChange,
  tags,
  onTagsChange,
  disabled = false,
  titleInvalid = false,
  gameInvalid = false,
  autoFocusGame = false,
}: ClipMetadataEditorProps) {
  const showTags = tags !== undefined && onTagsChange !== undefined

  return (
    <div className="flex min-w-0 flex-col gap-5">
      <div className="group relative min-w-0">
        <input
          value={title}
          onChange={(e) => onTitleChange(e.target.value)}
          maxLength={CLIP_TITLE_MAX}
          disabled={disabled}
          placeholder={t("Untitled")}
          aria-label={t("Title")}
          aria-invalid={titleInvalid || undefined}
          className={cn(
            "w-full border-b border-transparent bg-transparent pb-1.5 pr-7 text-lg font-semibold text-foreground",
            "outline-none transition-colors placeholder:text-foreground-faint",
            "focus-visible:border-border-strong",
            titleInvalid &&
              "border-destructive placeholder:text-destructive/60 focus-visible:border-destructive",
            disabled && "opacity-60",
          )}
        />
        {disabled ? null : (
          <PencilIcon
            aria-hidden
            className="text-foreground-faint pointer-events-none absolute top-0.5 right-0 size-4! shrink-0 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100"
          />
        )}
      </div>

      <div className="group relative min-w-0">
        <Textarea
          value={description}
          onChange={(e) => onDescriptionChange(e.target.value)}
          maxLength={CLIP_DESCRIPTION_MAX}
          disabled={disabled}
          rows={2}
          placeholder={t("Add a description…")}
          className={cn(
            // Integer line height: a fractional one (22.75px) pushes the
            // pickers below onto a half pixel, where Chromium rounds input
            // text and chip text differently and the label jumps on edit.
            "min-h-0 resize-none rounded-none border-0 bg-transparent px-0 py-0 pr-7 text-sm leading-6",
            "hover:border-0 hover:bg-transparent focus-visible:border-0 focus-visible:bg-transparent focus-visible:ring-0",
          )}
        />
        {disabled ? null : (
          <PencilIcon
            aria-hidden
            className="text-foreground-faint pointer-events-none absolute top-0 right-0 size-4! shrink-0 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100"
          />
        )}
      </div>

      <ClipMetadataSection label={t("Game")}>
        <GamePickerChip
          value={game}
          onChange={onGameChange}
          disabled={disabled}
          invalid={gameInvalid}
          promptOnMount={autoFocusGame}
        />
      </ClipMetadataSection>

      <ClipMetadataSection label={t("People")}>
        <PeoplePicker
          value={mentions}
          onChange={onMentionsChange}
          disabled={disabled}
        />
      </ClipMetadataSection>

      {showTags ? (
        <ClipMetadataSection label={t("Hashtags")}>
          <HashtagPicker
            value={tags}
            onChange={onTagsChange}
            disabled={disabled}
          />
        </ClipMetadataSection>
      ) : null}
    </div>
  )
}

export function ClipMetadataSection({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <div className="flex flex-col gap-2">
      <span className="text-foreground-muted text-xs font-semibold">
        {label}
      </span>
      <div className="flex flex-wrap items-center gap-1.5">{children}</div>
    </div>
  )
}

function GamePickerChip({
  value,
  onChange,
  disabled,
  invalid,
  promptOnMount,
}: {
  value: GameRow | null
  onChange: (game: GameRow | null) => void
  disabled: boolean
  invalid: boolean
  promptOnMount: boolean
}) {
  // A prompted editor opens the picker once, the first time the game is empty
  // and editing is allowed.
  const [editing, setEditing] = useState(false)
  const [prompted, setPrompted] = useState(false)
  if (!prompted && promptOnMount && !disabled && !value) {
    setPrompted(true)
    setEditing(true)
  }
  const rootRef = useRef<HTMLDivElement>(null)

  useOutsideDismiss(
    rootRef,
    editing,
    () => setEditing(false),
    (target) => target.closest("[data-slot=combobox-content]") !== null,
  )

  if (editing) {
    return (
      <div ref={rootRef} className="w-56 max-w-full">
        <GameCombobox
          value={value}
          onChange={(next) => {
            if (!next) return
            onChange(next)
            setEditing(false)
          }}
          disabled={disabled}
          invalid={invalid && !value}
          placeholder={t("Search game...")}
          allowClear={false}
          focusOnMount
          className="w-full"
          inputClassName={INLINE_PICKER_INPUT_CLASS}
        />
      </div>
    )
  }

  return (
    <div ref={rootRef} className="w-56 max-w-full">
      <Chip
        disabled={disabled}
        data-active={value ? "true" : undefined}
        onClick={() => {
          setEditing(true)
        }}
        className={cn(
          "flex w-full max-w-full justify-start",
          invalid &&
            !value &&
            "border-destructive text-destructive hover:border-destructive hover:text-destructive",
        )}
      >
        {value ? (
          <>
            <GameIcon src={value.iconUrl ?? value.logoUrl} name={value.name} />
            <span className="min-w-0 flex-1 truncate text-left">
              {value.name}
            </span>
          </>
        ) : (
          <>
            <Gamepad2Icon />
            <span className="min-w-0 flex-1 truncate text-left">
              {t("Add game")}
            </span>
          </>
        )}
        <ChevronRightIcon className="text-foreground-faint" />
      </Chip>
    </div>
  )
}
