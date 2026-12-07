import { t } from "@alloy/i18n"
import { AppMain } from "@alloy/ui/components/app-shell"
import { useQueryClient } from "@tanstack/react-query"
import {
  createFileRoute,
  notFound,
  Outlet,
  useNavigate,
} from "@tanstack/react-router"
import { UserXIcon } from "lucide-react"
import { useState } from "react"

import { EmptyState } from "@/components/feedback/empty-state"
import { RouteNotFoundState } from "@/components/feedback/route-state"
import { BlockedGate } from "@/components/routes/profile/blocked-gate"
import { ProfileIdentity } from "@/components/routes/profile/profile-identity"
import { ProfileIdentitySkeleton } from "@/components/routes/profile/profile-identity-skeleton"
import { ProfileTabsNav } from "@/components/routes/profile/profile-tabs-nav"
import { userClipsInfiniteQueryOptions } from "@/lib/clip-queries"
import { isHttpNotFound } from "@/lib/http-not-found"
import {
  setProfileViewerInCache,
  userProfileQueryOptions,
  userProfileViewerQueryOptions,
  useUserProfileQuery,
  useUserProfileViewerQuery,
} from "@/lib/user-queries"

export const Route = createFileRoute("/(app)/_app/u/$username")({
  loader: async ({ context, params }) => {
    const profileOptions = userProfileQueryOptions(params.username)
    const clipsOptions = userClipsInfiniteQueryOptions(params.username)
    const viewerOptions = userProfileViewerQueryOptions(params.username)
    try {
      await Promise.all([
        context.queryClient.ensureQueryData(profileOptions),
        context.queryClient.ensureQueryData(viewerOptions),
      ])
    } catch (error) {
      if (isHttpNotFound(error)) throw notFound()
      throw error
    }
    void context.queryClient.prefetchInfiniteQuery(clipsOptions)
  },
  notFoundComponent: UserNotFound,
  component: UserProfileLayout,
})

function UserNotFound() {
  return (
    <AppMain>
      <RouteNotFoundState
        variant="panel"
        title={t("User not found")}
        description={t("This user doesn't exist.")}
      />
    </AppMain>
  )
}

function UserProfileLayout() {
  const { username } = Route.useParams()
  const navigate = useNavigate()
  const profileQuery = useUserProfileQuery(username)
  const viewerQuery = useUserProfileViewerQuery(username)
  const queryClient = useQueryClient()
  const baseProfile = profileQuery.data ?? null
  const viewer = viewerQuery.data?.viewer
  const profile = baseProfile
    ? {
        ...baseProfile,
        counts: viewerQuery.data?.counts ?? baseProfile.counts,
      }
    : null
  const profileError = profileQuery.error ?? null
  // Reset the reveal gate on navigation between profiles. Comparing during
  // render keeps the next profile gated from its first frame.
  const [reveal, setReveal] = useState({ username, revealed: false })
  if (reveal.username !== username) {
    setReveal({ username, revealed: false })
  }
  const revealed = reveal.username === username && reveal.revealed

  const isBlockedView = !!(viewer && !viewer.isSelf && viewer.isBlocked)
  const gated = isBlockedView && !revealed

  return (
    <AppMain className="!px-0 !pt-0">
      <div
        aria-hidden={gated ? true : undefined}
        className={gated ? "pointer-events-none select-none" : undefined}
      >
        {profileError ? (
          <EmptyState
            icon={UserXIcon}
            size="lg"
            title={t("Couldn't load profile")}
          />
        ) : profile ? (
          <ProfileIdentity
            profile={profile}
            viewer={viewer}
            onViewerChange={(next) =>
              setProfileViewerInCache(queryClient, username, next)
            }
            tabs={
              <ProfileTabsNav username={username} counts={profile.counts} />
            }
          />
        ) : (
          <ProfileIdentitySkeleton />
        )}

        <div className="px-[var(--app-content-padding)]">
          {profile ? null : (
            <ProfileTabsNav username={username} className="mb-4 sm:mb-5" />
          )}
          <Outlet />
        </div>
      </div>

      <BlockedGate
        open={gated}
        handle={username}
        onReveal={() => setReveal({ username, revealed: true })}
        onCancel={() => {
          void navigate({ to: "/" })
        }}
      />
    </AppMain>
  )
}
