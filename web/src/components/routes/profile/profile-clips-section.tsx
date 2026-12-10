import { t } from "@alloy/i18n"
import { createMemo, Errored, Loading, Show } from "solid-js"

import { ClipSectionContent } from "@/components/clip/clip-section-content"
import {
  ClipsFilterBar,
  type GameOption,
} from "@/components/routes/profile/clips-filter-bar"
import {
  createProfileMediaList,
  getUserClipsPage,
  type ProfileMediaParams,
} from "@/lib/clip-queries"
import type { MediaFilter } from "@/lib/contracts"
import type { ProfileClipSort } from "@/lib/profile-all-search"
import { getUserProfileViewer } from "@/lib/user-queries"
import { Button } from "@/ui/components/button"
import { PageToolbar } from "@/ui/components/page-toolbar"

type ProfileClipsSectionProps = {
  username: string
  media: MediaFilter
  errorTitle: string
  emptyTitle: string
  emptyHint: string
  emptySeed: string
  sort: ProfileClipSort
  gameSlug: string | null
}

type GameOptionCount = GameOption & { count: number }

function mediaParams(props: {
  media: MediaFilter
  sort: ProfileClipSort
  gameSlug: string | null
}): ProfileMediaParams {
  return {
    tab: "all",
    media: props.media,
    sort: props.sort,
    game: props.gameSlug ?? undefined,
  }
}

function ClipsToolbar(
  props: ProfileClipsSectionProps & { gameOptions: GameOption[] },
) {
  return (
    <PageToolbar rail={false} class="-mt-4 sm:-mt-6">
      <ClipsFilterBar
        username={props.username}
        media={props.media}
        sort={props.sort}
        gameSlug={props.gameSlug}
        gameOptions={props.gameOptions}
      />
    </PageToolbar>
  )
}

function ClipsSectionFrame(props: {
  section: ProfileClipsSectionProps
  gameOptions: GameOption[]
}) {
  return (
    <section>
      <ClipsToolbar {...props.section} gameOptions={props.gameOptions} />
      <ClipSectionContent
        rows={null}
        error={null}
        errorTitle={props.section.errorTitle}
        emptySeed={`${props.section.emptySeed}-${props.section.gameSlug ?? "none"}`}
        emptyTitle={props.section.emptyTitle}
        emptyHint={props.section.emptyHint}
        listKey={`profile:${props.section.username}:${props.section.sort}:${props.section.gameSlug ?? ""}:${props.section.media}`}
        isOwnedByViewer={() => false}
        hide="author"
      />
    </section>
  )
}

function ProfileClipsSectionBody(props: ProfileClipsSectionProps) {
  const list = createProfileMediaList(() => ({
    username: props.username,
    params: mediaParams(props),
  }))
  // The newest uploads across every game, which keep the game filter's
  // options listed while one game is selected. Only the first page is used,
  // and a failure here must not take the list down.
  const recentClips = createMemo(async () => {
    try {
      const page = await getUserClipsPage(props.username, "recent", null)
      return page.items
    } catch {
      return []
    }
  })
  const viewer = createMemo(() => getUserProfileViewer(props.username))
  const isSelf = () => viewer().viewer?.isSelf ?? false

  const gameOptions = createMemo(() => {
    const map = new Map<string, GameOptionCount>()
    // Both lists can hold the same clip; count each one once.
    const seen = new Set<string>()
    for (const clip of [...recentClips(), ...list.items()]) {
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
  })

  const selectedGame = createMemo(() => {
    if (!props.gameSlug) return null
    return gameOptions().find((game) => game.slug === props.gameSlug) ?? null
  })

  const visible = () => list.items()
  // With no posts and no game or media filter to clear, the toolbar has
  // nothing to do.
  const showToolbar = () =>
    props.gameSlug !== null || props.media !== "all" || visible().length > 0

  return (
    <section>
      <Show when={showToolbar()}>
        <ClipsToolbar {...props} gameOptions={gameOptions()} />
      </Show>
      <ClipSectionContent
        rows={visible()}
        error={null}
        errorTitle={props.errorTitle}
        emptySeed={`${props.emptySeed}-${props.gameSlug ?? "none"}`}
        emptyTitle={
          props.gameSlug
            ? t("No clips for {game} yet", {
                game: selectedGame()?.name ?? t("this game"),
              })
            : props.media === "image"
              ? t("No screenshots yet")
              : props.media === "video"
                ? t("No clips uploaded yet")
                : props.emptyTitle
        }
        emptyHint={
          props.gameSlug
            ? t("Try a different game or clear the filter.")
            : props.emptyHint
        }
        listKey={`profile:${props.username}:${props.sort}:${props.gameSlug ?? ""}:${props.media}`}
        isOwnedByViewer={() => isSelf()}
        hide="author"
      />
      <Show when={list.hasMore()}>
        <Button
          variant="secondary"
          class="mt-6"
          disabled={list.loadingMore()}
          onClick={() => void list.loadMore()}
        >
          {list.loadingMore() ? t("Loading…") : t("Load more")}
        </Button>
      </Show>
    </section>
  )
}

function clipsFailure(section: ProfileClipsSectionProps) {
  return (error: () => unknown) => (
    <section>
      <ClipsToolbar {...section} gameOptions={[]} />
      <ClipSectionContent
        rows={null}
        error={error()}
        errorTitle={section.errorTitle}
        emptySeed={`${section.emptySeed}-${section.gameSlug ?? "none"}`}
        emptyTitle={section.emptyTitle}
        emptyHint={section.emptyHint}
        listKey={`profile:${section.username}:${section.sort}:${section.gameSlug ?? ""}:${section.media}`}
        isOwnedByViewer={() => false}
        hide="author"
      />
    </section>
  )
}

export function ProfileClipsSection(props: ProfileClipsSectionProps) {
  return (
    <Errored fallback={clipsFailure(props)}>
      <Loading
        fallback={<ClipsSectionFrame section={props} gameOptions={[]} />}
      >
        <ProfileClipsSectionBody {...props} />
      </Loading>
    </Errored>
  )
}
