import type { ClipRow, GameListRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { useDocumentEvent } from "@alloy/ui/hooks/use-document-event"
import { useWindowEvent } from "@alloy/ui/hooks/use-window-event"
import { cssVariables } from "@alloy/ui/lib/css-properties"
import { cn } from "@alloy/ui/lib/utils"
import { useNavigate } from "@tanstack/react-router"
import { FilmIcon, GamepadIcon, SearchIcon, UserIcon } from "lucide-react"
import { useCallback, useEffect, useId, useMemo, useRef } from "react"
import type { RefObject } from "react"
import { useShallow } from "zustand/react/shallow"

import { useActiveOption } from "@/hooks/use-active-option"
import { useOpenClipDialog } from "@/lib/clip-navigation"
import { errorMessage } from "@/lib/error-message"
import { type UserListRow, useSearchQuery } from "@/lib/search-api"

import { useAppSearchStore, useDeferredSearchQuery } from "./app-search"
import {
  ClipRowItem,
  EmptyBlock,
  GameRowItem,
  GroupLabel,
  SearchLoadingBar,
  SearchResultsSkeleton,
  UserRowItem,
} from "./search-result-items"

type FlatItem =
  | { kind: "game"; id: string; optionId: string; row: GameListRow }
  | { kind: "user"; id: string; optionId: string; row: UserListRow }
  | { kind: "clip"; id: string; optionId: string; row: ClipRow }

function resultOptionId(listboxId: string, id: string): string {
  return `${listboxId}-option-${encodeURIComponent(id)}`
}

function useSearchPopoverState(
  flat: FlatItem[],
  open: boolean,
  clear: () => void,
  setOpen: (value: boolean) => void,
) {
  const navigate = useNavigate()
  const openClipDialog = useOpenClipDialog()
  const { activeIndex, move, highlight } = useActiveOption(flat)
  const rootRef = useRef<HTMLDivElement | null>(null)

  const closePopover = useCallback(() => {
    setOpen(false)
  }, [setOpen])

  const commitClip = useCallback(
    (row: ClipRow) => {
      closePopover()
      clear()
      openClipDialog(row.id, row.gameRef ? row.gameRef.slug : null)
    },
    [clear, closePopover, openClipDialog],
  )

  const commitGame = useCallback(
    (row: GameListRow) => {
      closePopover()
      clear()
      // Clear before navigating — avoids a 1-frame flash of "old query,
      // new page" while navigation is in flight.
      void navigate({
        to: "/games/$gameId",
        params: { gameId: row.slug },
      })
    },
    [clear, closePopover, navigate],
  )

  const commitUser = useCallback(
    (row: UserListRow) => {
      closePopover()
      clear()
      void navigate({
        to: "/u/$username",
        params: { username: row.username },
      })
    },
    [clear, closePopover, navigate],
  )

  const onKeyDown = (event: KeyboardEvent) => {
    const target = event.target
    const wrapper = rootRef.current?.closest<HTMLElement>(
      '[data-slot="app-header-search"]',
    )
    if (!(target instanceof Node) || !wrapper?.contains(target)) return
    if (event.key === "Escape") {
      event.preventDefault()
      clear()
      return
    }
    if (flat.length === 0) return
    if (event.key === "ArrowDown") {
      event.preventDefault()
      move(1)
    } else if (event.key === "ArrowUp") {
      event.preventDefault()
      move(-1)
    } else if (event.key === "Enter") {
      const item = flat[activeIndex]
      if (!item) return
      event.preventDefault()
      if (item.kind === "clip") commitClip(item.row)
      else if (item.kind === "game") commitGame(item.row)
      else commitUser(item.row)
    }
  }

  // Window-scoped so ↓/↑/Esc work even when focus is still in the input.
  // Gated on `open` so other surfaces aren't intercepted.
  useWindowEvent("keydown", onKeyDown, undefined, open)

  const onPointerDown = useCallback(
    (event: PointerEvent) => {
      const target = event.target
      if (!(target instanceof Node)) return
      const wrapper = rootRef.current?.closest<HTMLElement>(
        '[data-slot="app-header-search"]',
      )
      if (wrapper && wrapper.contains(target)) return
      closePopover()
    },
    [closePopover],
  )
  useDocumentEvent("pointerdown", onPointerDown, undefined, open)

  return {
    activeIndex,
    highlight,
    commitClip,
    commitGame,
    commitUser,
    rootRef,
  }
}

function useFlatSearchResults(
  data: ReturnType<typeof useSearchQuery>["data"],
  listboxId: string,
): FlatItem[] {
  return useMemo<FlatItem[]>(
    () => [
      ...(data?.games ?? []).map<FlatItem>((row) => ({
        kind: "game",
        id: `game:${row.id}`,
        optionId: resultOptionId(listboxId, `game:${row.id}`),
        row,
      })),
      ...(data?.users ?? []).map<FlatItem>((row) => ({
        kind: "user",
        id: `user:${row.id}`,
        optionId: resultOptionId(listboxId, `user:${row.id}`),
        row,
      })),
      ...(data?.clips ?? []).map<FlatItem>((row) => ({
        kind: "clip",
        id: `clip:${row.id}`,
        optionId: resultOptionId(listboxId, `clip:${row.id}`),
        row,
      })),
    ],
    [data, listboxId],
  )
}

function useSearchInputA11y(
  bridgeRef: RefObject<HTMLSpanElement | null>,
  showPopover: boolean,
  hasListbox: boolean,
  listboxId: string,
  activeOptionId: string | undefined,
): void {
  useEffect(() => {
    const wrapper = bridgeRef.current?.closest<HTMLElement>(
      '[data-slot="app-header-search"]',
    )
    const input = wrapper?.querySelector<HTMLInputElement>("input")
    if (!input) return

    input.setAttribute("role", "combobox")
    input.setAttribute("aria-autocomplete", "list")
    input.setAttribute("aria-haspopup", "listbox")
    input.setAttribute("aria-expanded", showPopover ? "true" : "false")

    // The listbox only exists while there are results; the loading, error,
    // and empty states render a status message instead.
    if (hasListbox) input.setAttribute("aria-controls", listboxId)
    else input.removeAttribute("aria-controls")

    if (activeOptionId) {
      input.setAttribute("aria-activedescendant", activeOptionId)
    } else input.removeAttribute("aria-activedescendant")

    return () => {
      input.removeAttribute("role")
      input.removeAttribute("aria-autocomplete")
      input.removeAttribute("aria-haspopup")
      input.removeAttribute("aria-expanded")
      input.removeAttribute("aria-controls")
      input.removeAttribute("aria-activedescendant")
    }
  }, [activeOptionId, bridgeRef, hasListbox, listboxId, showPopover])
}

export function SearchResultsPopover() {
  const { query, open, setOpen, clear } = useAppSearchStore(
    useShallow(({ query, open, setOpen, clear }) => ({
      query,
      open,
      setOpen,
      clear,
    })),
  )
  const deferredQuery = useDeferredSearchQuery()
  const bridgeRef = useRef<HTMLSpanElement | null>(null)
  const listboxId = useId()

  const trimmedQuery = query.trim()

  const { data, isFetching, error } = useSearchQuery(deferredQuery, {
    enabled: open && deferredQuery.length > 0,
  })

  const flat = useFlatSearchResults(data, listboxId)

  const {
    activeIndex,
    highlight,
    commitClip,
    commitGame,
    commitUser,
    rootRef,
  } = useSearchPopoverState(flat, open, clear, setOpen)

  const showPopover = open && trimmedQuery.length > 0
  const hasListbox = showPopover && flat.length > 0
  const activeOptionId = hasListbox ? flat[activeIndex]?.optionId : undefined

  // Pending covers both the debounce/deferral gap (the live query hasn't
  // reached `deferredQuery` yet) and an in-flight request for the settled
  // query. Treating the gap as pending stops the popover flashing "No matches"
  // before the search has even started.
  const pending = isFetching || trimmedQuery !== deferredQuery

  useSearchInputA11y(
    bridgeRef,
    showPopover,
    hasListbox,
    listboxId,
    activeOptionId,
  )

  return (
    <>
      <span ref={bridgeRef} hidden />
      {showPopover ? (
        <div
          ref={rootRef}
          role="presentation"
          className={cn(
            "absolute top-[calc(100%+0.5rem)] right-0 left-0 z-50",
            "alloy-blur overflow-hidden rounded-md border",
            "animate-in animation-duration-100 fade-in-0 zoom-in-95",
          )}
          style={cssVariables({
            "--alloy-blur-opacity": "82%",
            "--alloy-blur-blur": "28px",
            "--alloy-blur-shadow":
              "0 24px 60px -28px var(--floating-shadow-strong-color)",
          })}
          onMouseDown={(event) => event.preventDefault()}
        >
          {pending ? <SearchLoadingBar /> : null}
          <SearchResultsBody
            listboxId={listboxId}
            query={deferredQuery}
            pending={pending}
            error={error}
            flat={flat}
            activeIndex={activeIndex}
            onHover={highlight}
            onCommitClip={commitClip}
            onCommitGame={commitGame}
            onCommitUser={commitUser}
          />
        </div>
      ) : null}
    </>
  )
}

type SearchResultsBodyProps = {
  listboxId: string
  query: string
  pending: boolean
  error: Error | null
  flat: FlatItem[]
  activeIndex: number
  onHover: (index: number) => void
  onCommitClip: (row: ClipRow) => void
  onCommitGame: (row: GameListRow) => void
  onCommitUser: (row: UserListRow) => void
}

function SearchResultsBody({
  listboxId,
  query,
  pending,
  error,
  flat,
  activeIndex,
  onHover,
  onCommitClip,
  onCommitGame,
  onCommitUser,
}: SearchResultsBodyProps) {
  const hasResults = flat.length > 0
  // Stale-while-revalidate: as long as we have results (even from the previous
  // keystroke, kept via `keepPreviousData`) we keep showing them. The loading
  // bar at the popover's top edge is the only "fetching" signal, so typing
  // never tears the list down. Skeletons and the empty/error states are
  // reserved for when there is genuinely nothing to display.
  if (!hasResults) {
    return (
      <output className="block">
        {pending ? (
          <SearchResultsSkeleton />
        ) : error ? (
          <EmptyBlock
            icon={<SearchIcon />}
            title={t("Couldn't search")}
            hint={errorMessage(error, t("Search failed"))}
          />
        ) : (
          <EmptyBlock
            icon={<SearchIcon />}
            title={t("No matches")}
            hint={t(
              "Nothing found for {query}. Try a different title, game, file, or user.",
              { query: `"${query}"` },
            )}
          />
        )}
      </output>
    )
  }

  const games = flat.filter(
    (i): i is Extract<FlatItem, { kind: "game" }> => i.kind === "game",
  )
  const users = flat.filter(
    (i): i is Extract<FlatItem, { kind: "user" }> => i.kind === "user",
  )
  const clips = flat.filter(
    (i): i is Extract<FlatItem, { kind: "clip" }> => i.kind === "clip",
  )
  const firstUserIndex = games.length
  const firstClipIndex = games.length + users.length

  return (
    <div
      id={listboxId}
      role="listbox"
      aria-label={t("Search results")}
      className={cn(
        "flex max-h-[70vh] flex-col overflow-y-auto pt-0.5",
        // Subtle header-row typographic style used across the app.
        "font-sans",
      )}
    >
      {games.length > 0 ? (
        <section role="group" aria-label={t("Games")}>
          <GroupLabel icon={<GamepadIcon />}>{t("Games")}</GroupLabel>
          <ul role="presentation">
            {games.map((item, localIdx) => {
              const globalIdx = localIdx
              return (
                <li key={item.id} role="presentation">
                  <GameRowItem
                    id={item.optionId}
                    row={item.row}
                    active={activeIndex === globalIdx}
                    onHover={() => onHover(globalIdx)}
                    onSelect={() => onCommitGame(item.row)}
                  />
                </li>
              )
            })}
          </ul>
        </section>
      ) : null}
      {users.length > 0 ? (
        <section role="group" aria-label={t("Users")}>
          <GroupLabel icon={<UserIcon />}>{t("Users")}</GroupLabel>
          <ul role="presentation">
            {users.map((item, localIdx) => {
              const globalIdx = firstUserIndex + localIdx
              return (
                <li key={item.id} role="presentation">
                  <UserRowItem
                    id={item.optionId}
                    row={item.row}
                    active={activeIndex === globalIdx}
                    onHover={() => onHover(globalIdx)}
                    onSelect={() => onCommitUser(item.row)}
                  />
                </li>
              )
            })}
          </ul>
        </section>
      ) : null}
      {clips.length > 0 ? (
        <section role="group" aria-label={t("Clips")}>
          <GroupLabel icon={<FilmIcon />}>{t("Clips")}</GroupLabel>
          <ul role="presentation">
            {clips.map((item, localIdx) => {
              const globalIdx = firstClipIndex + localIdx
              return (
                <li key={item.id} role="presentation">
                  <ClipRowItem
                    id={item.optionId}
                    row={item.row}
                    active={activeIndex === globalIdx}
                    onHover={() => onHover(globalIdx)}
                    onSelect={() => onCommitClip(item.row)}
                  />
                </li>
              )
            })}
          </ul>
        </section>
      ) : null}
    </div>
  )
}
