import { t } from "@alloy/i18n"
import type { RouteProps } from "@solidjs/router"

import { ProfileClipsSection } from "@/components/routes/profile/profile-clips-section"
import { parseProfileClipSearch } from "@/lib/profile-all-search"
import { useRouteSearch } from "@/lib/route-search"

/** `/u/:username/all`: the profile's Posts tab. */
export default function ProfileAllTab(props: RouteProps<"/u/:username/all">) {
  const search = useRouteSearch(parseProfileClipSearch)

  return (
    <ProfileClipsSection
      username={props.params.username}
      media={search().media ?? "all"}
      sort={search().sort ?? "recent"}
      gameSlug={search().game ?? null}
      errorTitle={t("Couldn't load posts")}
      emptySeed="profile-all-empty"
      emptyTitle={t("No posts yet")}
      emptyHint={t("Clips and screenshots from this user will show up here.")}
    />
  )
}
