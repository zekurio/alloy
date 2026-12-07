import type { UserClip } from "@alloy/api"
import type { MediaFilter } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import { PageToolbar } from "@alloy/ui/components/page-toolbar"
import { useInfiniteQuery } from "@tanstack/react-query"
import { useMemo } from "react"

import { ClipSectionContent } from "@/components/clip/clip-section-content"
import { profileMediaQueryOptions } from "@/lib/clip-queries"
import type { ProfileClipSort } from "@/lib/profile-all-search"

import { ClipsFilterBar } from "./clips-filter-bar"

type ProfileClipsSectionProps = {
  username: string
  media: MediaFilter
  clips: UserClip[] | null
  error: Error | null
  errorTitle: string
  emptyTitle: string
  emptyHint: string
  emptySeed: string
  isSelf: boolean
  sort: ProfileClipSort
  gameSlug: string | null
}

export function ProfileClipsSection({
  username,
  media,
  clips,
  error,
  errorTitle,
  emptyTitle,
  emptyHint,
  emptySeed,
  isSelf,
  sort,
  gameSlug,
}: ProfileClipsSectionProps) {
  const query = useInfiniteQuery(
    profileMediaQueryOptions(username, {
      tab: "all",
      media,
      sort,
      game: gameSlug ?? undefined,
    }),
  )
  const gameOptions = useMemo(() => {
    if (!clips && !query.data) return []
    const map = new Map<
      string,
      {
        slug: string
        name: string
        iconUrl: string | null
        logoUrl: string | null
        count: number
      }
    >()
    // Both lists can hold the same clip; count each one once.
    const seen = new Set<string>()
    for (const clip of [
      ...(clips ?? []),
      ...(query.data?.pages.flatMap((page) => page.items) ?? []),
    ]) {
      if (seen.has(clip.id)) continue
      seen.add(clip.id)
      const ref = clip.gameRef
      if (!ref) continue
      const existing = map.get(ref.slug)
      if (existing) {
        existing.count += 1
        continue
      }
      map.set(ref.slug, {
        slug: ref.slug,
        name: ref.name,
        iconUrl: ref.iconUrl,
        logoUrl: ref.logoUrl,
        count: 1,
      })
    }
    // Most-posted first, like the home and Library chip rows.
    return [...map.values()].sort(
      (a, b) => b.count - a.count || a.name.localeCompare(b.name),
    )
  }, [clips, query.data])

  const selectedGame = useMemo(() => {
    if (!gameSlug) return null
    return gameOptions.find((game) => game.slug === gameSlug) ?? null
  }, [gameOptions, gameSlug])

  const visible = query.data
    ? query.data.pages.flatMap((page) => page.items)
    : null
  // With no posts and no game or media filter to clear, the toolbar has
  // nothing to do.
  const showToolbar =
    gameSlug !== null ||
    media !== "all" ||
    visible === null ||
    query.isPlaceholderData ||
    visible.length > 0

  return (
    <section>
      {showToolbar ? (
        <PageToolbar rail={false} className="-mt-4 sm:-mt-6">
          <ClipsFilterBar
            username={username}
            media={media}
            sort={sort}
            gameSlug={gameSlug}
            gameOptions={gameOptions}
          />
        </PageToolbar>
      ) : null}
      <ClipSectionContent
        rows={visible}
        error={query.error ?? (query.data ? null : error)}
        errorTitle={errorTitle}
        emptySeed={`${emptySeed}-${gameSlug ?? "none"}`}
        emptyTitle={
          gameSlug
            ? t("No clips for {game} yet", {
                game: selectedGame?.name ?? t("this game"),
              })
            : media === "image"
              ? t("No screenshots yet")
              : media === "video"
                ? t("No clips uploaded yet")
                : emptyTitle
        }
        emptyHint={
          gameSlug ? t("Try a different game or clear the filter.") : emptyHint
        }
        listKey={`profile:${username}:${sort}:${gameSlug ?? ""}:${media}`}
        isOwnedByViewer={() => isSelf}
        hide="author"
      />
      {query.hasNextPage ? (
        <Button
          variant="secondary"
          className="mt-6"
          disabled={query.isFetchingNextPage}
          onClick={() => {
            void query.fetchNextPage()
          }}
        >
          {query.isFetchingNextPage ? t("Loading…") : t("Load more")}
        </Button>
      ) : null}
    </section>
  )
}
