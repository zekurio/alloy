import { t } from "@alloy/i18n"
import type { ComponentProps, JSX } from "@solidjs/web"
import {
  createMemo,
  createSignal,
  createUniqueId,
  For,
  omit,
  Show,
  type Accessor,
} from "solid-js"

import type { UserSummary } from "@/api/schema.gen"
import { useSearchResults } from "@/components/game/game-combobox"
import { useActiveOption } from "@/hooks/use-active-option"
import { sanitizeTag } from "@/lib/clip-fields"
import { currentUser } from "@/lib/session"
import { searchTags } from "@/lib/tag-queries"
import { useDebouncedValue } from "@/lib/use-debounced-value"
import { userChipData } from "@/lib/user-display"
import { searchUsers } from "@/lib/user-queries"
import { Avatar, AvatarFallback, AvatarImage } from "@/ui/components/avatar"
import { Chip } from "@/ui/components/chip"
import { useDocumentEvent } from "@/ui/hooks/use-document-event"
import { AtSignIcon, ChevronRightIcon, HashIcon, XIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

/**
 * Calls `onDismiss` on a pointer press outside `root()` while `enabled()`,
 * unless `ignoreTarget` claims the pressed element.
 */
export function useOutsideDismiss(
  root: Accessor<HTMLElement | undefined>,
  enabled: Accessor<boolean>,
  onDismiss: () => void,
  ignoreTarget?: (target: Element) => boolean,
) {
  useDocumentEvent(
    "pointerdown",
    (event) => {
      const target = event.target
      if (!(target instanceof Element)) return
      if (root()?.contains(target)) return
      if (ignoreTarget?.(target)) return
      onDismiss()
    },
    undefined,
    enabled,
  )
}

function useInlinePicker() {
  // `null` while the picker shows its chip; the typed text while it is open.
  const [draftState, setDraftState] = createSignal<string | null>(null)
  const open = () => draftState() !== null
  const draft = () => draftState() ?? ""
  const debouncedDraft = useDebouncedValue(draft, 200)
  let input: HTMLInputElement | undefined
  let root: HTMLDivElement | undefined

  // The input only mounts while the picker is open, so attaching it is the
  // moment to focus it (once it is in the document).
  const attachInput = (element: HTMLInputElement) => {
    input = element
    queueMicrotask(() => element.focus())
  }
  const setOpen = (next: boolean) => {
    setDraftState(next ? "" : null)
  }
  const setDraft = (next: string) => {
    setDraftState((current) => (current === null ? current : next))
  }

  useOutsideDismiss(
    () => root,
    open,
    () => setOpen(false),
  )

  return {
    open,
    draft,
    debouncedDraft,
    setDraft,
    setOpen,
    focusInput: () => input?.focus(),
    /**
     * Closes from the keyboard: the input unmounts, so focus returns to the
     * chip that opened it instead of falling to the page.
     */
    closeToChip: () => {
      setOpen(false)
      queueMicrotask(() => root?.querySelector("button")?.focus())
    },
    attachInput,
    attachRoot: (element: HTMLDivElement) => (root = element),
  }
}

function pickerOptionId(listboxId: string, index: number): string {
  return `${listboxId}-option-${index}`
}

function PickerListbox<Option>(props: {
  id: string
  options: readonly Option[]
  activeIndex: number
  onPick: (option: Option) => void
  renderOption: (option: Option) => JSX.Element
}) {
  return (
    <div
      id={props.id}
      role="listbox"
      class="border-border-strong bg-surface-raised absolute top-full left-0 z-20 mt-1 max-h-56 w-full overflow-y-auto rounded-lg border p-1 shadow-md"
    >
      <For each={props.options}>
        {(option, index) => (
          <button
            id={pickerOptionId(props.id, index())}
            type="button"
            role="option"
            aria-selected={index() === props.activeIndex ? "true" : "false"}
            class={cn(
              "hover:bg-foreground/6 flex h-8 w-full items-center gap-2 rounded-md px-3 text-left text-sm",
              index() === props.activeIndex && "bg-foreground/6",
            )}
            onMouseDown={(event) => {
              event.preventDefault()
              props.onPick(option)
            }}
          >
            {props.renderOption(option)}
          </button>
        )}
      </For>
    </div>
  )
}

function PickerChipTrigger(props: {
  icon: JSX.Element
  label: string
  disabled: boolean
  onClick: () => void
}) {
  return (
    <Chip
      disabled={props.disabled}
      onClick={() => props.onClick()}
      class="flex w-full justify-start"
    >
      {props.icon}
      <span class="min-w-0 flex-1 truncate text-left">{props.label}</span>
      <ChevronRightIcon class="text-foreground-faint" />
    </Chip>
  )
}

type PickerInputShellProps = {
  icon: JSX.Element
  value: string
  onChange: (value: string) => void
  /**
   * Rewrites typed text before `onChange` sees it; the input shows the
   * result even when it equals the current value (a rejected character).
   */
  normalize?: (value: string) => string
  onKeyDown?: (event: KeyboardEvent) => void
  inputRef: (element: HTMLInputElement) => void
  placeholder: string
  disabled: boolean
  label: string
  completion?: string | null
  /** Combobox wiring: associated listbox id, its open state, active option id. */
  listboxId?: string
  listExpanded?: boolean
  activeOptionId?: string
} & Omit<ComponentProps<"span">, "onChange" | "onKeyDown">

function PickerInputShell(props: PickerInputShellProps) {
  const rest = omit(
    props,
    "icon",
    "value",
    "onChange",
    "normalize",
    "onKeyDown",
    "inputRef",
    "placeholder",
    "disabled",
    "label",
    "completion",
    "listboxId",
    "listExpanded",
    "activeOptionId",
    "class",
  )
  return (
    <span
      class={cn(
        "flex h-8 w-full items-center gap-2 rounded-full border border-border bg-surface px-3 text-sm leading-4 font-medium text-foreground",
        "focus-within:border-accent-border focus-within:ring-2 focus-within:ring-accent-border/20",
        "[&_svg:not([class*='size-'])]:size-4",
        props.disabled && "opacity-60",
        props.class,
      )}
      {...rest}
    >
      {props.icon}
      <span class="relative min-w-0 flex-1">
        <Show when={props.completion}>
          {(completion) => (
            <span
              aria-hidden="true"
              class="pointer-events-none absolute inset-0 flex items-center overflow-hidden font-medium whitespace-pre"
            >
              <span class="invisible">{props.value}</span>
              <span class="text-foreground-faint">
                {completionTail(props.value, completion())}
              </span>
            </span>
          )}
        </Show>
        <input
          ref={props.inputRef}
          value={props.value}
          onInput={(event) => {
            const typed = event.currentTarget.value
            const next = props.normalize ? props.normalize(typed) : typed
            if (next !== typed) event.currentTarget.value = next
            props.onChange(next)
          }}
          onKeyDown={(event) => props.onKeyDown?.(event)}
          disabled={props.disabled}
          placeholder={props.placeholder}
          aria-label={props.label}
          role={props.listboxId ? "combobox" : undefined}
          aria-autocomplete={props.listboxId ? "list" : undefined}
          aria-expanded={
            props.listboxId
              ? props.listExpanded
                ? "true"
                : "false"
              : undefined
          }
          aria-controls={props.listExpanded ? props.listboxId : undefined}
          aria-activedescendant={props.activeOptionId}
          class="placeholder:text-foreground-muted relative z-10 w-full bg-transparent text-sm leading-4 font-medium outline-none"
        />
      </span>
    </span>
  )
}

function completionTail(value: string, completion: string): string {
  if (!value) return completion
  if (!completion.toLowerCase().startsWith(value.toLowerCase())) return ""
  return completion.slice(value.length)
}

function UserAvatar(props: { user: UserSummary; class?: string }) {
  const chip = () => userChipData(props.user)
  return (
    <Avatar size="sm" class={props.class}>
      <Show when={chip().avatar.src}>
        {(src) => <AvatarImage src={src()} alt={props.user.username} />}
      </Show>
      <AvatarFallback
        style={{
          "background-color": chip().avatar.bg,
          color: chip().avatar.fg,
        }}
      />
    </Avatar>
  )
}

export function PeoplePicker(props: {
  value: UserSummary[]
  onChange: (next: UserSummary[]) => void
  disabled: boolean
}) {
  const selectedIds = createMemo(() => new Set(props.value.map((u) => u.id)))

  return (
    <>
      <For each={props.value} keyed={(user) => user.id}>
        {(user) => (
          <PersonChip
            user={user()}
            disabled={props.disabled}
            onRemove={() =>
              props.onChange(props.value.filter((u) => u.id !== user().id))
            }
          />
        )}
      </For>
      <PeopleSearchPopover
        selectedIds={selectedIds()}
        disabled={props.disabled}
        onPick={(user) => props.onChange([...props.value, user])}
      />
    </>
  )
}

function PersonChip(props: {
  user: UserSummary
  onRemove: () => void
  disabled: boolean
}) {
  const label = () => props.user.username

  return (
    <span
      class={cn(
        "inline-flex h-8 items-center gap-1.5 rounded-full border border-border bg-surface-raised py-0.5 pr-2 pl-1 text-sm text-foreground",
        props.disabled && "opacity-60",
      )}
    >
      <UserAvatar user={props.user} />
      <span class="max-w-[10rem] min-w-0 truncate font-medium">{label()}</span>
      <button
        type="button"
        aria-label={t("Remove {name}", { name: label() })}
        onClick={() => props.onRemove()}
        disabled={props.disabled}
        class="text-foreground-faint hover:text-foreground transition-colors"
      >
        <XIcon class="size-3.5" />
      </button>
    </span>
  )
}

function PeopleSearchPopover(props: {
  selectedIds: Set<string>
  onPick: (user: UserSummary) => void
  disabled: boolean
}) {
  const viewerId = () => currentUser()?.id ?? null
  const picker = useInlinePicker()
  const search = useSearchResults(picker.debouncedDraft, searchUsers)
  const listboxId = createUniqueId()

  const candidates = createMemo(() =>
    search
      .items()
      .filter((row) => !props.selectedIds.has(row.id) && row.id !== viewerId()),
  )
  const active = useActiveOption(candidates)

  const trimmed = () => picker.debouncedDraft().trim()
  const listOpen = () =>
    picker.open() &&
    picker.debouncedDraft() === picker.draft() &&
    trimmed().length > 0 &&
    candidates().length > 0
  const suggestion = () =>
    listOpen() ? (candidates()[active.activeIndex()] ?? null) : null
  const suggestionLabel = () => suggestion()?.username ?? null

  const pick = (user: UserSummary) => {
    props.onPick(user)
    picker.setDraft("")
    picker.focusInput()
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (listOpen() && event.key === "ArrowDown") {
      event.preventDefault()
      active.move(1)
      return
    }
    if (listOpen() && event.key === "ArrowUp") {
      event.preventDefault()
      active.move(-1)
      return
    }
    if (
      event.key === "Enter" ||
      event.key === "Tab" ||
      event.key === "ArrowRight"
    ) {
      const current = suggestion()
      if (current) {
        event.preventDefault()
        pick(current)
      }
      return
    }
    if (event.key === "Escape") {
      event.preventDefault()
      picker.closeToChip()
    }
  }

  return (
    <div ref={picker.attachRoot} class="relative w-56 max-w-full">
      <Show
        when={picker.open()}
        fallback={
          <PickerChipTrigger
            icon={<AtSignIcon />}
            label={t("Tag people")}
            disabled={props.disabled}
            onClick={() => picker.setOpen(true)}
          />
        }
      >
        <PickerInputShell
          icon={<AtSignIcon class="text-foreground-muted size-4" />}
          value={picker.draft()}
          onChange={picker.setDraft}
          onKeyDown={onKeyDown}
          inputRef={picker.attachInput}
          placeholder={t("Search people...")}
          disabled={props.disabled}
          label={t("Search people")}
          completion={suggestionLabel()}
          listboxId={listboxId}
          listExpanded={listOpen()}
          activeOptionId={
            listOpen()
              ? pickerOptionId(listboxId, active.activeIndex())
              : undefined
          }
          title={
            suggestionLabel()
              ? t("Press Enter to add {name}", {
                  name: suggestionLabel() ?? "",
                })
              : trimmed().length > 0
                ? t("No inline match")
                : undefined
          }
        />
        <Show when={listOpen()}>
          <PickerListbox
            id={listboxId}
            options={candidates()}
            activeIndex={active.activeIndex()}
            onPick={pick}
            renderOption={(user) => (
              <>
                <UserAvatar user={user} class="shrink-0" />
                <span class="min-w-0 flex-1 truncate">{user.username}</span>
              </>
            )}
          />
        </Show>
      </Show>
    </div>
  )
}

export function HashtagPicker(props: {
  value: string[]
  onChange: (tags: string[]) => void
  disabled: boolean
}) {
  return (
    <>
      <For each={props.value}>
        {(tag) => (
          <span
            class={cn(
              "inline-flex h-8 items-center gap-1 rounded-full border border-border bg-surface-raised pr-2.5 pl-3 text-sm text-foreground",
              props.disabled && "opacity-60",
            )}
          >
            {"#"}
            {tag}
            <button
              type="button"
              aria-label={t("Remove #{tag}", { tag })}
              onClick={() =>
                props.onChange(props.value.filter((other) => other !== tag))
              }
              disabled={props.disabled}
              class="text-foreground-faint hover:text-foreground transition-colors"
            >
              <XIcon class="size-3.5" />
            </button>
          </span>
        )}
      </For>
      <HashtagInputPopover
        value={props.value}
        onChange={props.onChange}
        disabled={props.disabled}
      />
    </>
  )
}

function HashtagInputPopover(props: {
  value: string[]
  onChange: (tags: string[]) => void
  disabled: boolean
}) {
  const picker = useInlinePicker()
  const search = useSearchResults(picker.debouncedDraft, searchTags, {
    keepPrevious: true,
  })
  const listboxId = createUniqueId()

  const commit = (raw: string) => {
    const tag = sanitizeTag(raw)
    picker.setDraft("")
    picker.focusInput()
    if (!tag) return
    if (props.value.includes(tag)) return
    props.onChange([...props.value, tag])
  }

  const suggestions = createMemo(() => {
    const selected = new Set(props.value)
    return search.items().filter((tag) => !selected.has(tag))
  })

  const active = useActiveOption(suggestions)

  const listOpen = () =>
    picker.open() &&
    picker.debouncedDraft() === picker.draft() &&
    picker.draft().trim().length > 0 &&
    suggestions().length > 0
  const suggestion = () =>
    listOpen() ? (suggestions()[active.activeIndex()] ?? null) : null

  const onKeyDown = (e: KeyboardEvent) => {
    if (listOpen() && e.key === "ArrowDown") {
      e.preventDefault()
      active.move(1)
      return
    }
    if (listOpen() && e.key === "ArrowUp") {
      e.preventDefault()
      active.move(-1)
      return
    }
    if (e.key === "Tab" || e.key === "ArrowRight") {
      const current = suggestion()
      if (current) {
        e.preventDefault()
        commit(current)
      }
      return
    }
    // Enter commits the highlighted suggestion only once the user has
    // explicitly navigated the list; otherwise it adds the tag exactly as
    // typed, so a near-match suggestion never silently overrides it.
    if (e.key === "Enter") {
      e.preventDefault()
      const current = suggestion()
      commit(active.navigated() && current ? current : picker.draft())
      return
    }
    if (e.key === " " || e.key === ",") {
      e.preventDefault()
      commit(picker.draft())
      return
    }
    if (
      e.key === "Backspace" &&
      picker.draft() === "" &&
      props.value.length > 0
    ) {
      props.onChange(props.value.slice(0, -1))
      return
    }
    if (e.key === "Escape") {
      e.preventDefault()
      picker.closeToChip()
    }
  }

  return (
    <div ref={picker.attachRoot} class="relative w-56 max-w-full">
      <Show
        when={picker.open()}
        fallback={
          <PickerChipTrigger
            icon={<HashIcon />}
            label={t("Add hashtag")}
            disabled={props.disabled}
            onClick={() => picker.setOpen(true)}
          />
        }
      >
        <PickerInputShell
          icon={<HashIcon class="text-foreground-muted size-4" />}
          value={picker.draft()}
          normalize={sanitizeTag}
          onChange={picker.setDraft}
          onKeyDown={onKeyDown}
          inputRef={picker.attachInput}
          placeholder={t("Add hashtag...")}
          disabled={props.disabled}
          label={t("Add hashtag")}
          completion={suggestion()}
          listboxId={listboxId}
          listExpanded={listOpen()}
          activeOptionId={
            listOpen()
              ? pickerOptionId(listboxId, active.activeIndex())
              : undefined
          }
          title={
            suggestion()
              ? t("Press Tab to add #{tag}", { tag: suggestion() ?? "" })
              : t("Type a tag and press Enter")
          }
        />
        <Show when={listOpen()}>
          <PickerListbox
            id={listboxId}
            options={suggestions()}
            activeIndex={active.activeIndex()}
            onPick={commit}
            renderOption={(tag) => (
              <>
                <HashIcon class="text-foreground-faint size-3.5 shrink-0" />
                <span class="min-w-0 flex-1 truncate">{tag}</span>
              </>
            )}
          />
        </Show>
      </Show>
    </div>
  )
}
