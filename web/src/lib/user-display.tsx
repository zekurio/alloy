import { t } from "@alloy/i18n"
import { Show } from "solid-js"

import { Avatar, AvatarFallback, AvatarImage } from "@/ui/components/avatar"
import { useImageLoaded } from "@/ui/hooks/use-image-loaded"
import { pastelAvatarColors, pastelBannerGradient } from "@/ui/lib/pastel"
import { cn } from "@/ui/lib/utils"

/**
 * Display helpers for users: name, avatar tint and image, banner.
 *
 * | Legacy                            | New                                       |
 * | --------------------------------- | ----------------------------------------- |
 * | `useUserChipData(user)`           | `useUserChipData(() => user)` (accessor in, accessor out) |
 * | `<TintedAvatar className=...>`    | `<TintedAvatar class=...>`                |
 * | `<UserBanner className=...>`      | `<UserBanner class=...>`                  |
 */

type DisplayUser = {
  id?: string
  username?: string | null
  displayName?: string | null
  image?: string | null
  banner?: string | null
}

/**
 * The URL to load a user image from. v1 user image fields already hold a
 * root-relative `/api/v1/assets/users/<key>?v=<version>` (or an absolute URL),
 * so this only drops blanks.
 */
export function userImageSrc(
  src: string | null | undefined,
): string | undefined {
  const value = src?.trim()
  return value ? value : undefined
}

/**
 * Pulls a stable display label from the chosen display name, then the handle.
 */
export function displayName(user: DisplayUser | null | undefined): string {
  if (!user) return t("user")
  if (user.displayName && user.displayName.trim()) {
    return user.displayName.trim()
  }
  if (user.username && user.username.trim()) {
    return user.username.trim()
  }
  return t("user")
}

export type UserAvatar = {
  src?: string
  bg: string
  fg: string
}

/**
 * Everything needed to render an avatar for a user. `src` may be undefined
 * (show an `AvatarFallback` tinted with `bg`/`fg`). The tint is derived from
 * the user id (or display label as fallback) so each user stays distinct.
 */
export function userAvatar(user: DisplayUser | null | undefined): UserAvatar {
  const tint = pastelAvatarColors(user?.id ?? displayName(user))
  return {
    src: userImageSrc(user?.image),
    bg: tint.bg,
    fg: tint.fg,
  }
}

export type UserChipData = {
  name: string
  avatar: UserAvatar
}

export function userChipData(
  user: DisplayUser | null | undefined,
): UserChipData {
  return { name: displayName(user), avatar: userAvatar(user) }
}

/** `userChipData` for a reactive user. */
export function useUserChipData(
  user: () => DisplayUser | null | undefined,
): () => UserChipData {
  return () => userChipData(user())
}

type AvatarSize = "sm" | "md" | "nav" | "lg" | "xl" | "2xl"

export interface TintedAvatarProps {
  avatar: UserAvatar
  alt?: string
  size?: AvatarSize
  class?: string
}

/** A user avatar tinted with the user's colors behind the image and icon. */
export function TintedAvatar(props: TintedAvatarProps) {
  const tint = () => ({ background: props.avatar.bg, color: props.avatar.fg })
  return (
    <Avatar size={props.size} class={props.class} style={tint()}>
      <Show when={props.avatar.src}>
        {(src) => <AvatarImage src={src()} alt={props.alt ?? ""} />}
      </Show>
      <AvatarFallback style={tint()} />
    </Avatar>
  )
}

export interface UserBannerProps {
  user: DisplayUser | null | undefined
  fit?: "cover" | "contain"
  class?: string
}

export function UserBanner(props: UserBannerProps) {
  // Only a dedicated banner image is rendered — there is no avatar-derived
  // fallback. Callers that want a different empty state (e.g. the frosted
  // profile header) check `user.banner` themselves and render their own.
  const bannerSrc = () => userImageSrc(props.user?.banner)
  return (
    <div
      aria-hidden="true"
      class={cn(
        "absolute inset-0 isolate overflow-hidden rounded-[inherit]",
        props.class,
      )}
      style={{
        background: pastelBannerGradient(
          props.user?.id ?? displayName(props.user),
        ),
      }}
    >
      <Show when={bannerSrc()} keyed>
        {(src) => <UserBannerImage src={src} fit={props.fit ?? "cover"} />}
      </Show>
    </div>
  )
}

function UserBannerImage(props: { src: string; fit: "cover" | "contain" }) {
  const image = useImageLoaded(() => props.src)

  return (
    <>
      <Show
        when={props.fit === "contain"}
        fallback={
          <img
            ref={image.ref}
            src={props.src}
            alt=""
            aria-hidden="true"
            decoding="async"
            fetchpriority="high"
            loading="eager"
            onLoad={image.markLoaded}
            onError={image.markError}
            class={cn(
              "absolute inset-0 size-full rounded-[inherit] object-cover brightness-90 transition-opacity duration-150",
              image.loaded() ? "opacity-100" : "opacity-0",
            )}
          />
        }
      >
        <div
          class={cn(
            "bg-background absolute inset-0 flex items-center justify-center rounded-[inherit] transition-opacity duration-150",
            image.loaded() ? "opacity-100" : "opacity-0",
          )}
        >
          {/* Blurred full-bleed wash fills the side edges when the viewport is
              wider than the 1500x375 upload, so the banner stays whole. */}
          <img
            src={props.src}
            alt=""
            aria-hidden="true"
            decoding="async"
            fetchpriority="high"
            loading="eager"
            class="pointer-events-none absolute inset-0 size-full scale-125 object-cover opacity-50 blur-3xl"
          />
          <img
            ref={image.ref}
            src={props.src}
            alt=""
            aria-hidden="true"
            decoding="async"
            fetchpriority="high"
            loading="eager"
            onLoad={image.markLoaded}
            onError={image.markError}
            class="relative h-full w-auto max-w-full object-contain shadow-[0_0_48px_rgb(0_0_0/0.45)] brightness-90"
          />
        </div>
      </Show>
      <Show when={image.status() === "loading"}>
        <div
          aria-hidden="true"
          class="bg-muted absolute inset-0 rounded-[inherit]"
        />
      </Show>
    </>
  )
}
