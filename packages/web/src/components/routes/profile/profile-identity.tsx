import type { ProfileCounts, ProfileViewer, PublicUser } from "@alloy/api"
import { t, tp } from "@alloy/i18n"
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "@alloy/ui/components/avatar"
import { Button } from "@alloy/ui/components/button"
import { cn } from "@alloy/ui/lib/utils"
import { PencilIcon } from "lucide-react"
import type { ReactNode } from "react"

import { ProfileActions } from "@/components/profile/profile-actions"
import { APP_BANNER_HEIGHT_CLASS } from "@/lib/banner-layout"
import { useOpenSettings } from "@/lib/use-open-settings"
import { userAvatar, UserBanner } from "@/lib/user-display"

import { StatInline } from "./stat-inline"

type ProfileData = {
  user: PublicUser
  counts: ProfileCounts
}

type ProfileIdentityProps = {
  profile: ProfileData
  viewer: ProfileViewer | null | undefined
  onViewerChange: (viewer: ProfileViewer) => void
  /** The section switcher, set beside the actions so it costs no row. */
  tabs?: ReactNode
}

export function ProfileIdentity({
  profile,
  viewer,
  onViewerChange,
  tabs,
}: ProfileIdentityProps) {
  const { user, counts } = profile
  const handle = user.username
  const avatar = userAvatar(user)
  const editProfile = useOpenSettings("profile")
  const actionNode = viewer?.isSelf ? (
    <Button variant="secondary" onClick={editProfile}>
      <PencilIcon />
      {t("Edit profile")}
    </Button>
  ) : viewer?.isBlocked && !viewer.isBlockedBy ? (
    <ProfileActions
      targetHandle={handle}
      viewer={viewer}
      onChange={onViewerChange}
    />
  ) : null

  return (
    <div className="flex w-full flex-col">
      {/* Full-width banner */}
      <section
        className={cn(
          "relative w-full overflow-hidden",
          APP_BANNER_HEIGHT_CLASS,
        )}
      >
        <UserBanner user={user} />
        {/* A light shade under the header, so bright artwork doesn't glare
            against the chrome above it. */}
        <div
          aria-hidden
          className="from-background/60 pointer-events-none absolute inset-x-0 top-0 h-16 bg-gradient-to-b to-transparent"
        />
        {/* Fades the banner into the page so bright artwork doesn't end in
            a hard edge under the avatar. */}
        <div
          aria-hidden
          className="from-background via-background/50 pointer-events-none absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t to-transparent"
        />
      </section>

      {/* Profile info bar */}
      <div className="px-[var(--app-content-padding)] pb-3 sm:pb-4">
        <div className="flex items-end gap-3 sm:gap-4">
          {/* Avatar — overlaps the banner above */}
          <Avatar
            size="2xl"
            style={{ background: avatar.bg, color: avatar.fg }}
            className={cn(
              "ring-background !size-16 shrink-0 ring-[3px]",
              "sm:!size-24 sm:ring-4",
              "-mt-8 sm:-mt-12",
            )}
          >
            {avatar.src ? (
              <AvatarImage
                src={avatar.src}
                alt={handle}
                fetchPriority="high"
                loading="eager"
              />
            ) : null}
            <AvatarFallback
              style={{ background: avatar.bg, color: avatar.fg }}
            />
          </Avatar>

          {/* Profile identity */}
          <div className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-x-6 gap-y-3">
            <div className="min-w-0">
              <h1 className="font-display text-foreground truncate text-lg font-bold sm:text-2xl">
                {handle}
              </h1>
              <StatInline
                value={counts.clips + counts.screenshots}
                label={tp(counts.clips + counts.screenshots, "post", "posts")}
              />
            </div>

            {tabs || actionNode ? (
              <div className="flex shrink-0 items-center gap-3">
                {tabs}
                {actionNode}
              </div>
            ) : null}
          </div>
        </div>
      </div>
    </div>
  )
}
