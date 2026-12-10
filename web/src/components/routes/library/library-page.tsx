import { t } from "@alloy/i18n"
import { useNavigate } from "@solidjs/router"
import type { JSX } from "@solidjs/web"
import {
  createMemo,
  createSignal,
  For,
  Loading,
  Show,
  type Accessor,
} from "solid-js"

import type { MediaFilter } from "@/api/schema.gen"
import { ClipGrid } from "@/components/clip/clip-grid"
import {
  FilterChipRail,
  type FilterChipOption,
} from "@/components/clip/filter-chip-rail"
import { MediaFilterControl } from "@/components/clip/media-filter-control"
import {
  SortDropdown,
  type SortDropdownOption,
} from "@/components/clip/sort-dropdown"
import { ToolbarChipButton } from "@/components/clip/toolbar-controls"
import { EmptyState } from "@/components/feedback/empty-state"
import { useDeferredSearchQuery } from "@/components/search/app-search"
import { useUploadQueue } from "@/components/upload/upload-flow-context"
import type { QueueItem } from "@/components/upload/upload-queue-types"
import {
  type ClipRow,
  createUserClipsList,
  warmClipDetailCache,
} from "@/lib/clip-queries"
import { type LibrarySort, toLibrarySearch } from "@/lib/library-search"
import { currentUser } from "@/lib/session"
import { useInfiniteScrollSentinel } from "@/lib/use-infinite-scroll-sentinel"
import { AppMainColumn, AppMainScroll } from "@/ui/components/app-shell"
import { Button } from "@/ui/components/button"
import { GameIcon } from "@/ui/components/game-icon"
import { LoadingState } from "@/ui/components/loading-state"
import { PageToolbar } from "@/ui/components/page-toolbar"
import { Spinner } from "@/ui/components/spinner"
import {
  AlertCircleIcon,
  BanIcon,
  LayersIcon,
  SearchXIcon,
  SquareCheckIcon,
} from "@/ui/icons"

import { buildLibraryGroups, type LibraryGroupView } from "./library-data"
import { filterLibraryClips, type LibraryVisibility } from "./library-entries"
import { UploadedClipCard } from "./library-entry-cards"
import { libraryClipHref, librarySearchHref } from "./library-entry-navigation"
import {
  LibrarySelectionBar,
  SelectableClip,
  useLibrarySelection,
  type LibrarySelection,
} from "./library-selection"
import { LibraryVisibilityFilter } from "./library-visibility-filter"

const LIBRARY_SORT_OPTIONS: ReadonlyArray<SortDropdownOption<LibrarySort>> = [
  { key: "recent", label: t("Newest") },
  { key: "oldest", label: t("Oldest") },
]

export function LibraryPage(props: { sort: LibrarySort; media: MediaFilter }) {
  const navigate = useNavigate()
  const deferredQuery = useDeferredSearchQuery()
  const [groupKey, setGroupKey] = createSignal<string | null>(null)
  const [visibility, setVisibility] = createSignal<LibraryVisibility>("any")
  const uploadQueue = useUploadQueue()
  const model = useLibraryContentModel({
    media: () => props.media,
    visibility,
    query: deferredQuery,
    groupKey,
    sort: () => props.sort,
  })
  // The defaults stay out of the URL; the editor gets the same filters so
  // prev/next and "back" mirror this grid.
  const search = () => toLibrarySearch({ sort: props.sort, media: props.media })
  const transferByClipId = createMemo(
    () => new Map(uploadQueue.queue.map((item) => [item.id, item])),
  )
  const selection = useLibrarySelection(model.rows)

  // Everything but the game chips and the Select toggle is known before the
  // first page lands, so the loading frame shows the same toolbar.
  const toolbarControls = (selectButton: JSX.Element) => (
    <div class="flex shrink-0 items-center gap-2">
      <MediaFilterControl
        value={props.media}
        onChange={(next) => {
          navigate(
            librarySearchHref(
              "/library",
              toLibrarySearch({ sort: props.sort, media: next }),
            ),
          )
        }}
      />
      <LibraryVisibilityFilter value={visibility()} onChange={setVisibility} />
      {selectButton}
      <SortDropdown
        value={props.sort}
        options={LIBRARY_SORT_OPTIONS}
        renderOptionLink={(opt, active) => (linkProps) => (
          <a
            {...linkProps}
            href={librarySearchHref(
              "/library",
              toLibrarySearch({ sort: opt.key, media: props.media }),
            )}
            data-active={active ? "true" : undefined}
          />
        )}
      />
    </div>
  )
  const selectButton = () => (
    <ToolbarChipButton
      icon={<SquareCheckIcon />}
      label={t("Select")}
      onClick={() => selection.setPicking(true)}
    />
  )

  return (
    <Loading
      fallback={
        <AppMainColumn class="relative">
          <PageToolbar pinned rail={false}>
            <LibraryToolbar
              groups={[]}
              groupKey={null}
              onGroupChange={() => {}}
            />
            {toolbarControls(selectButton())}
          </PageToolbar>
          <AppMainScroll class="!pt-0">
            <section class="flex w-full flex-col gap-6">
              <LoadingState class="py-16" />
            </section>
          </AppMainScroll>
        </AppMainColumn>
      }
    >
      <AppMainColumn class="relative">
        <PageToolbar pinned rail={false}>
          <LibraryToolbar
            groups={model.groups()}
            groupKey={groupKey()}
            onGroupChange={setGroupKey}
          />
          {toolbarControls(
            <Show when={!selection.selecting()}>{selectButton()}</Show>,
          )}
        </PageToolbar>
        {/* While picking, the scroll end clears the floating action bar so the
            last row's pick boxes stay reachable. */}
        <AppMainScroll class={selection.selecting() ? "!pt-0 !pb-24" : "!pt-0"}>
          <section class="flex w-full flex-col gap-6">
            <LibraryBody
              rows={model.rows()}
              transferByClipId={transferByClipId()}
              loading={model.loading()}
              hasAnything={model.hasAnything()}
              query={deferredQuery()}
              selection={selection}
              onOpen={(row) => {
                warmClipDetailCache(row)
                navigate(libraryClipHref(row.id, search()))
              }}
              onIntent={(row) => warmClipDetailCache(row)}
            />
            <LibraryPagingSentinel paging={model.paging} />
          </section>
        </AppMainScroll>
        <LibrarySelectionBar
          selection={selection}
          total={model.rows().length}
        />
      </AppMainColumn>
    </Loading>
  )
}

function useLibraryContentModel(input: {
  media: Accessor<MediaFilter>
  visibility: Accessor<LibraryVisibility>
  query: Accessor<string>
  groupKey: Accessor<string | null>
  sort: Accessor<LibrarySort>
}) {
  const list = createUserClipsList(() => ({
    username: currentUser()?.username ?? "",
    sort: input.sort(),
  }))
  const uploaded = list.items

  const groups = createMemo(() => buildLibraryGroups(uploaded()))

  const rows = createMemo(() => {
    const key = input.groupKey()
    const active = key
      ? (groups().find((group) => group.key === key) ?? null)
      : null
    return filterLibraryClips(uploaded(), {
      active,
      media: input.media(),
      visibility: input.visibility(),
      query: input.query(),
    })
  })
  // A filter can hide every loaded clip while older pages may still match;
  // keep loading rather than claiming the library has nothing here.
  const loading = () => list.hasMore() && !list.loadMoreError()
  const paging: LibraryPaging = {
    pageMarker: () => uploaded().length,
    hasNextPage: list.hasMore,
    isFetchingNextPage: list.loadingMore,
    error: () => Boolean(list.loadMoreError()),
    // A first page that is being refetched rejects the call (not ready);
    // the list starts over when it lands.
    fetchNextPage: () => list.loadMore().catch(() => undefined),
  }

  return {
    groups,
    rows,
    loading,
    hasAnything: () => uploaded().length > 0,
    paging,
  }
}

type LibraryPaging = {
  /** Changes with every page that lands. */
  pageMarker: Accessor<number>
  hasNextPage: Accessor<boolean>
  isFetchingNextPage: Accessor<boolean>
  error: Accessor<boolean>
  fetchNextPage: () => Promise<void>
}

function LibraryPagingSentinel(props: { paging: LibraryPaging }) {
  const sentinelRef = useInfiniteScrollSentinel(
    props.paging.fetchNextPage,
    () => props.paging.hasNextPage() && !props.paging.error(),
    props.paging.isFetchingNextPage,
  )
  // Remount per page so a sentinel still in view after a page lands (a
  // filter can hide most of it) is observed afresh and loads the next.
  const sentinelKey = () =>
    props.paging.hasNextPage() ? `page-${props.paging.pageMarker()}` : null
  return (
    <Show when={sentinelKey()} keyed>
      {(key) => (
        <div
          ref={sentinelRef}
          data-page={key}
          class="flex min-h-6 items-center justify-center"
        >
          <Show
            when={props.paging.isFetchingNextPage()}
            fallback={
              <Show when={props.paging.error()}>
                <div
                  role="alert"
                  class="text-foreground-muted flex items-center gap-2 text-xs"
                >
                  <AlertCircleIcon class="text-destructive size-4" />
                  <span>{t("Couldn't load more clips")}</span>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => void props.paging.fetchNextPage()}
                  >
                    {t("Retry")}
                  </Button>
                </div>
              </Show>
            }
          >
            <Spinner class="size-3" />
          </Show>
        </div>
      )}
    </Show>
  )
}

const ALL_GAMES = "__all"

function LibraryToolbar(props: {
  groups: LibraryGroupView[]
  groupKey: string | null
  onGroupChange: (groupKey: string | null) => void
}) {
  const options = (): FilterChipOption<string>[] => [
    { key: ALL_GAMES, label: t("All games") },
    ...props.groups.map((group) => ({
      key: group.key,
      label: group.label,
      icon:
        group.kind === "no-game" ? (
          <BanIcon />
        ) : (
          <GameIcon src={group.iconUrl} name={group.label} />
        ),
    })),
  ]

  return (
    <FilterChipRail
      options={options()}
      activeKey={props.groupKey ?? ALL_GAMES}
      onSelect={(key) => props.onGroupChange(key === ALL_GAMES ? null : key)}
    />
  )
}

function LibraryBody(props: {
  rows: ClipRow[]
  transferByClipId: Map<string, QueueItem>
  loading: boolean
  hasAnything: boolean
  query: string
  selection: LibrarySelection
  onOpen: (row: ClipRow) => void
  onIntent: (row: ClipRow) => void
}) {
  return (
    <Show
      when={props.rows.length > 0}
      fallback={
        <Show when={!props.loading} fallback={<LoadingState class="py-16" />}>
          <Show
            when={props.hasAnything}
            fallback={
              <EmptyState
                icon={LayersIcon}
                size="lg"
                fill
                title={t("Your library is empty")}
                hint={t("Captures and clips will appear here.")}
              />
            }
          >
            <EmptyState
              icon={SearchXIcon}
              size="lg"
              fill
              title={t("No captures here")}
              hint={
                props.query.trim()
                  ? t("Try a different search or filter.")
                  : t("Pick another game or add a capture.")
              }
            />
          </Show>
        </Show>
      }
    >
      <ClipGrid>
        <For each={props.rows} keyed={(row) => row.id}>
          {(row) => (
            <SelectableClip
              title={row().title}
              selected={props.selection.ids().has(row().id)}
              selecting={props.selection.selecting()}
              onToggle={() => props.selection.toggle(row().id)}
            >
              <UploadedClipCard
                row={row()}
                transfer={props.transferByClipId.get(row().id)}
                onOpen={() => props.onOpen(row())}
                onIntent={() => props.onIntent(row())}
              />
            </SelectableClip>
          )}
        </For>
      </ClipGrid>
    </Show>
  )
}
