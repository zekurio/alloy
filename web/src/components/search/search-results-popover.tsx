import { t } from "@alloy/i18n"
import { useNavigate } from "@solidjs/router"
import {
  createEffect,
  createMemo,
  createSignal,
  createUniqueId,
  For,
  Show,
  type Accessor,
} from "solid-js"

import type { Clip, GameListItem } from "@/api/schema.gen"
import { useActiveOption } from "@/hooks/use-active-option"
import { gameHref, userProfileHref } from "@/lib/app-paths"
import { useOpenClipDialog } from "@/lib/clip-navigation"
import { errorMessage } from "@/lib/error-message"
import {
  getSearchResults,
  type SearchResults,
  type UserListRow,
} from "@/lib/search-api"
import { useDocumentEvent } from "@/ui/hooks/use-document-event"
import { useWindowEvent } from "@/ui/hooks/use-window-event"
import { FilmIcon, GamepadIcon, SearchIcon, UserIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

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
  | { kind: "game"; id: string; optionId: string; row: GameListItem }
  | { kind: "user"; id: string; optionId: string; row: UserListRow }
  | { kind: "clip"; id: string; optionId: string; row: Clip }

type ItemOf<K extends FlatItem["kind"]> = Extract<FlatItem, { kind: K }>

function resultOptionId(listboxId: string, id: string): string {
  return `${listboxId}-option-${encodeURIComponent(id)}`
}

const SEARCH_WRAPPER = '[data-slot="app-header-search"]'

/**
 * The search request for the settled query, read imperatively rather than
 * through a suspending memo: the popover keeps the previous results on screen
 * while the next ones load (legacy `keepPreviousData`), and nothing about a
 * search in flight may reach the page's `<Loading>` boundaries.
 */
function useSearchRequest(query: Accessor<string>, enabled: Accessor<boolean>) {
  const [data, setData] = createSignal<SearchResults | null>(null)
  const [error, setError] = createSignal<unknown>(null)
  // The query whose request last finished. Only the request's own callbacks
  // write; "fetching" is derived from it, so a new query reads as in flight
  // in the same frame it appears.
  const [settled, setSettled] = createSignal<string | null>(null)

  createEffect(
    () => (enabled() ? query() : null),
    (q) => {
      if (q === null) return
      let current = true
      getSearchResults(q).then(
        (results) => {
          if (!current) return
          setData(results)
          setError(null)
          setSettled(q)
        },
        (cause: unknown) => {
          if (!current) return
          setError(cause)
          setSettled(q)
        },
      )
      return () => {
        current = false
      }
    },
  )

  const fetching = () => enabled() && settled() !== query()
  return { data, error, fetching }
}

function flatResults(
  data: SearchResults | null,
  listboxId: string,
): FlatItem[] {
  if (!data) return []
  const game = (row: GameListItem): FlatItem => ({
    kind: "game",
    id: `game:${row.id}`,
    optionId: resultOptionId(listboxId, `game:${row.id}`),
    row,
  })
  const user = (row: UserListRow): FlatItem => ({
    kind: "user",
    id: `user:${row.id}`,
    optionId: resultOptionId(listboxId, `user:${row.id}`),
    row,
  })
  const clip = (row: Clip): FlatItem => ({
    kind: "clip",
    id: `clip:${row.id}`,
    optionId: resultOptionId(listboxId, `clip:${row.id}`),
    row,
  })
  return [
    ...data.games.map(game),
    ...data.users.map(user),
    ...data.clips.map(clip),
  ]
}

export function SearchResultsPopover() {
  const search = useAppSearchStore()
  const deferredQuery = useDeferredSearchQuery()
  const navigate = useNavigate()
  const openClipDialog = useOpenClipDialog()
  const listboxId = createUniqueId()
  let bridge: HTMLSpanElement | undefined

  const trimmedQuery = () => search.query().trim()
  const request = useSearchRequest(
    deferredQuery,
    () => search.open() && deferredQuery().length > 0,
  )
  const flat = createMemo(() => flatResults(request.data(), listboxId))
  const active = useActiveOption(flat)

  const showPopover = () => search.open() && trimmedQuery().length > 0
  const hasListbox = () => showPopover() && flat().length > 0
  const activeOptionId = () =>
    hasListbox() ? flat()[active.activeIndex()]?.optionId : undefined

  // Pending covers both the debounce gap (the live query hasn't reached
  // `deferredQuery` yet) and an in-flight request for the settled query.
  // Treating the gap as pending stops the popover flashing "No matches"
  // before the search has even started.
  const pending = () => request.fetching() || trimmedQuery() !== deferredQuery()

  const closePopover = () => search.setOpen(false)

  const commitClip = (row: Clip) => {
    closePopover()
    search.clear()
    openClipDialog(row.id, row.gameRef ? row.gameRef.slug : null)
  }

  const commitGame = (row: GameListItem) => {
    closePopover()
    // Clear before navigating — avoids a 1-frame flash of "old query,
    // new page" while navigation is in flight.
    search.clear()
    navigate(gameHref(row.slug))
  }

  const commitUser = (row: UserListRow) => {
    closePopover()
    search.clear()
    navigate(userProfileHref(row.username))
  }

  const wrapper = () => bridge?.closest<HTMLElement>(SEARCH_WRAPPER) ?? null

  // Window-scoped so ↓/↑/Esc work even when focus is still in the input.
  // Gated on `open` so other surfaces aren't intercepted.
  useWindowEvent(
    "keydown",
    (event) => {
      const target = event.target
      if (!(target instanceof Node) || !wrapper()?.contains(target)) return
      if (event.key === "Escape") {
        event.preventDefault()
        search.clear()
        return
      }
      const items = flat()
      if (items.length === 0) return
      if (event.key === "ArrowDown") {
        event.preventDefault()
        active.move(1)
      } else if (event.key === "ArrowUp") {
        event.preventDefault()
        active.move(-1)
      } else if (event.key === "Enter") {
        const item = items[active.activeIndex()]
        if (!item) return
        event.preventDefault()
        if (item.kind === "clip") commitClip(item.row)
        else if (item.kind === "game") commitGame(item.row)
        else commitUser(item.row)
      }
    },
    undefined,
    search.open,
  )

  useDocumentEvent(
    "pointerdown",
    (event) => {
      const target = event.target
      if (!(target instanceof Node)) return
      if (wrapper()?.contains(target)) return
      closePopover()
    },
    undefined,
    search.open,
  )

  // The input belongs to the header; the combobox wiring is set on it here,
  // where the listbox state lives.
  createEffect(
    () => ({
      expanded: showPopover(),
      controls: hasListbox() ? listboxId : null,
      activeDescendant: activeOptionId() ?? null,
    }),
    (a11y) => {
      const input = wrapper()?.querySelector<HTMLInputElement>("input")
      if (!input) return
      input.setAttribute("role", "combobox")
      input.setAttribute("aria-autocomplete", "list")
      input.setAttribute("aria-haspopup", "listbox")
      input.setAttribute("aria-expanded", a11y.expanded ? "true" : "false")
      // The listbox only exists while there are results; the loading, error,
      // and empty states render a status message instead.
      if (a11y.controls) input.setAttribute("aria-controls", a11y.controls)
      else input.removeAttribute("aria-controls")
      if (a11y.activeDescendant) {
        input.setAttribute("aria-activedescendant", a11y.activeDescendant)
      } else input.removeAttribute("aria-activedescendant")
      return () => {
        input.removeAttribute("role")
        input.removeAttribute("aria-autocomplete")
        input.removeAttribute("aria-haspopup")
        input.removeAttribute("aria-expanded")
        input.removeAttribute("aria-controls")
        input.removeAttribute("aria-activedescendant")
      }
    },
  )

  return (
    <>
      <span ref={(el) => (bridge = el)} hidden />
      <Show when={showPopover()}>
        <div
          role="presentation"
          class={cn(
            "absolute top-[calc(100%+0.5rem)] right-0 left-0 z-50",
            "bg-popover text-popover-foreground border-border-strong overflow-hidden rounded-lg border shadow-md",
            "animate-in animation-duration-100 fade-in-0 zoom-in-95",
          )}
          onMouseDown={(event) => event.preventDefault()}
        >
          <Show when={pending()}>
            <SearchLoadingBar />
          </Show>
          <SearchResultsBody
            listboxId={listboxId}
            query={deferredQuery()}
            pending={pending()}
            error={request.error()}
            flat={flat()}
            activeIndex={active.activeIndex()}
            onHover={active.highlight}
            onCommitClip={commitClip}
            onCommitGame={commitGame}
            onCommitUser={commitUser}
          />
        </div>
      </Show>
    </>
  )
}

type SearchResultsBodyProps = {
  listboxId: string
  query: string
  pending: boolean
  error: unknown
  flat: FlatItem[]
  activeIndex: number
  onHover: (index: number) => void
  onCommitClip: (row: Clip) => void
  onCommitGame: (row: GameListItem) => void
  onCommitUser: (row: UserListRow) => void
}

function SearchResultsBody(props: SearchResultsBodyProps) {
  const games = createMemo(() =>
    props.flat.filter((i): i is ItemOf<"game"> => i.kind === "game"),
  )
  const users = createMemo(() =>
    props.flat.filter((i): i is ItemOf<"user"> => i.kind === "user"),
  )
  const clips = createMemo(() =>
    props.flat.filter((i): i is ItemOf<"clip"> => i.kind === "clip"),
  )
  const firstUserIndex = () => games().length
  const firstClipIndex = () => games().length + users().length

  // Stale-while-revalidate: as long as we have results (even from the previous
  // keystroke) we keep showing them. The loading bar at the popover's top edge
  // is the only "fetching" signal, so typing never tears the list down.
  // Skeletons and the empty/error states are reserved for when there is
  // genuinely nothing to display.
  return (
    <Show
      when={props.flat.length > 0}
      fallback={
        <output class="block">
          <Show when={!props.pending} fallback={<SearchResultsSkeleton />}>
            <Show
              when={props.error}
              fallback={
                <EmptyBlock
                  icon={<SearchIcon />}
                  title={t("No matches")}
                  hint={t(
                    "Nothing found for {query}. Try a different title, game, file, or user.",
                    { query: `"${props.query}"` },
                  )}
                />
              }
            >
              {(error) => (
                <EmptyBlock
                  icon={<SearchIcon />}
                  title={t("Couldn't search")}
                  hint={errorMessage(error(), t("Search failed"))}
                />
              )}
            </Show>
          </Show>
        </output>
      }
    >
      <div
        id={props.listboxId}
        role="listbox"
        aria-label={t("Search results")}
        class={cn(
          "flex max-h-[70vh] flex-col overflow-y-auto pt-0.5",
          // Subtle header-row typographic style used across the app.
          "font-sans",
        )}
      >
        <Show when={games().length > 0}>
          <section role="group" aria-label={t("Games")}>
            <GroupLabel icon={<GamepadIcon />}>{t("Games")}</GroupLabel>
            <ul role="presentation">
              <For each={games()}>
                {(item, localIdx) => (
                  <li role="presentation">
                    <GameRowItem
                      id={item.optionId}
                      row={item.row}
                      active={props.activeIndex === localIdx()}
                      onHover={() => props.onHover(localIdx())}
                      onSelect={() => props.onCommitGame(item.row)}
                    />
                  </li>
                )}
              </For>
            </ul>
          </section>
        </Show>
        <Show when={users().length > 0}>
          <section role="group" aria-label={t("Users")}>
            <GroupLabel icon={<UserIcon />}>{t("Users")}</GroupLabel>
            <ul role="presentation">
              <For each={users()}>
                {(item, localIdx) => (
                  <li role="presentation">
                    <UserRowItem
                      id={item.optionId}
                      row={item.row}
                      active={
                        props.activeIndex === firstUserIndex() + localIdx()
                      }
                      onHover={() =>
                        props.onHover(firstUserIndex() + localIdx())
                      }
                      onSelect={() => props.onCommitUser(item.row)}
                    />
                  </li>
                )}
              </For>
            </ul>
          </section>
        </Show>
        <Show when={clips().length > 0}>
          <section role="group" aria-label={t("Clips")}>
            <GroupLabel icon={<FilmIcon />}>{t("Clips")}</GroupLabel>
            <ul role="presentation">
              <For each={clips()}>
                {(item, localIdx) => (
                  <li role="presentation">
                    <ClipRowItem
                      id={item.optionId}
                      row={item.row}
                      active={
                        props.activeIndex === firstClipIndex() + localIdx()
                      }
                      onHover={() =>
                        props.onHover(firstClipIndex() + localIdx())
                      }
                      onSelect={() => props.onCommitClip(item.row)}
                    />
                  </li>
                )}
              </For>
            </ul>
          </section>
        </Show>
      </div>
    </Show>
  )
}
