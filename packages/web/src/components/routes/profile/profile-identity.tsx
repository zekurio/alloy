import type { ProfileCounts, ProfileViewer, PublicUser } from "@alloy/api"
import { t } from "@alloy/i18n"
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "@alloy/ui/components/avatar"
import { Button } from "@alloy/ui/components/button"
import { cn } from "@alloy/ui/lib/utils"
import { UserRoundCogIcon } from "lucide-react"

import { ProfileActions } from "@/components/profile/profile-actions"
import { PROFILE_PAGE_BANNER_HEIGHT_CLASS } from "@/lib/banner-layout"
import { formatMonthYear } from "@/lib/date-format"
import { useOpenSettings } from "@/lib/use-open-settings"
import { userAvatar, UserBanner } from "@/lib/user-display"

type ProfileData = {
  user: PublicUser
  counts: ProfileCounts
}

type ProfileIdentityProps = {
  profile: ProfileData
  viewer: ProfileViewer | null | undefined
  onViewerChange: (viewer: ProfileViewer) => void
}

export function ProfileIdentity({
  profile,
  viewer,
  onViewerChange,
}: ProfileIdentityProps) {
  const { user } = profile
  const handle = user.username
  const avatar = userAvatar(user)
  const editProfile = useOpenSettings("profile")
  const actionNode = viewer?.isSelf ? (
    <Button variant="secondary" onClick={editProfile}>
      <UserRoundCogIcon />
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
          PROFILE_PAGE_BANNER_HEIGHT_CLASS,
        )}
      >
        <UserBanner user={user} />
        {/* A light shade under the header, so bright artwork doesn't glare
            against the chrome above it. */}
        <div
          aria-hidden
          className="from-background/85 pointer-events-none absolute inset-x-0 top-0 h-20 bg-gradient-to-b to-transparent"
        />
        {/* Fades the banner into the page so bright artwork doesn't end in
            a hard edge under the avatar. */}
        <div
          aria-hidden
          className="from-background via-background/35 pointer-events-none absolute inset-x-0 bottom-0 h-2/3 bg-gradient-to-t to-transparent"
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

          {/* Profile identity. The action lines up with the name, not with
              the name and join date together. */}
          <div className="flex min-w-0 flex-1 items-start justify-between gap-3">
            <div className="min-w-0">
              <h1 className="font-display text-foreground truncate text-lg sm:text-2xl">
                {handle}
              </h1>
              {/* The tabs below already count clips and screenshots, so this
                  line says something they don't. */}
              <p className="text-foreground-dim text-sm">
                {t("Joined {date}", { date: formatMonthYear(user.createdAt) })}
              </p>
            </div>

            {actionNode ? <div className="shrink-0">{actionNode}</div> : null}
          </div>
        </div>
      </div>
    </div>
  )
}
