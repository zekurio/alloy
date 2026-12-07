import { t } from "@alloy/i18n"
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "@alloy/ui/components/avatar"
import { Callout } from "@alloy/ui/components/callout"
import {
  DropdownMenu,
  DropdownMenuTrigger,
} from "@alloy/ui/components/dropdown-menu"
import { Section, SectionContent } from "@alloy/ui/components/section"
import { cn } from "@alloy/ui/lib/utils"
import { useForm, useStore } from "@tanstack/react-form"
import { CameraIcon, CircleAlertIcon, ImageIcon } from "lucide-react"
import type { ReactNode } from "react"

import type { useClickAnchor } from "@/hooks/use-click-anchor"
import { authClient } from "@/lib/auth-client"
import { PROFILE_BANNER_ASPECT_CLASS } from "@/lib/banner-layout"
import { errorMessage } from "@/lib/error-message"
import { validateDisplayName, validateUsername } from "@/lib/form-validators"
import { oidcUsernameNote } from "@/lib/oidc-managed"
import {
  normalizeProfileIdentity,
  profileIdentityChanged,
  profileIdentityPatch,
} from "@/lib/profile-identity"
import { refreshAfterWrite } from "@/lib/refresh-after-write"
import { displayName, userAvatar, UserBanner } from "@/lib/user-display"

import { MediaEditOverlay, type MediaKind } from "./profile-media-controls"
import { ProfileTextField } from "./profile-text-field"
import { useSettingsSave, useSettingsSaveBar } from "./settings-save-context"
import { useProfileMedia } from "./use-profile-media"

type ProfileCardProps = {
  userId: string
  initialUsername: string
  initialDisplayName: string
  image: string
  banner: string
  /** Set by the OIDC provider on sign-in, so shown read-only. */
  usernameManaged: boolean
  providerName: string | null
}

type ProfileAvatarPreviewProps = {
  avatar: ReturnType<typeof userAvatar>
  previewName: string
  showImage: boolean
}

type IdentityTextFieldConfig = {
  autoComplete: string
  description?: ReactNode
  disabled?: boolean
  label: string
  name: "username" | "displayName"
  onChangeValue?: (value: string) => string
  placeholder?: string
  required?: boolean
  validate: (value: string) => string | undefined
}

function ProfileAvatarPreview({
  avatar,
  previewName,
  showImage,
}: ProfileAvatarPreviewProps) {
  const style = { background: avatar.bg, color: avatar.fg }

  return (
    // Fills the sized wrapper button so the preview avatar tracks the
    // responsive size-16/size-24 zone.
    <Avatar size="2xl" style={style} className="!size-full">
      {showImage && avatar.src ? (
        <AvatarImage
          src={avatar.src}
          alt={previewName}
          fetchPriority="high"
          loading="eager"
        />
      ) : null}
      <AvatarFallback style={style} />
    </Avatar>
  )
}

/** Centered camera overlay shown on hover for the banner and avatar zones. */
const CENTER_EDIT_OVERLAY = (
  <MediaEditOverlay>
    <CameraIcon className="size-4 text-white" />
  </MediaEditOverlay>
)

/**
 * The banner's resting edit mark, so the preview reads as editable before
 * anyone hovers it.
 */
const BANNER_EDIT_OVERLAY = (
  <>
    {/* Fades into the card like the profile page's banner. */}
    <span
      aria-hidden
      className="from-surface-sunken via-surface-sunken/35 pointer-events-none absolute inset-x-0 bottom-0 h-2/3 bg-gradient-to-t to-transparent"
    />
    {CENTER_EDIT_OVERLAY}
    <span
      aria-hidden
      className="absolute top-2.5 right-2.5 grid size-8 place-items-center rounded-full bg-black/70 text-white ring-1 ring-white/15 backdrop-blur-sm transition-opacity group-hover:opacity-0"
    >
      <CameraIcon className="size-4" />
    </span>
  </>
)

export function ProfileCard({
  userId,
  initialUsername,
  initialDisplayName,
  image,
  banner,
  usernameManaged,
  providerName,
}: ProfileCardProps) {
  const media = useProfileMedia({ image, banner })
  const bannerUser = {
    id: userId,
    image: media.profileImage || null,
    banner: media.profileBanner || null,
  }
  const initialIdentity = {
    username: initialUsername,
    displayName: initialDisplayName,
  }
  const form = useForm({
    defaultValues: initialIdentity,
    onSubmit: async ({ value, formApi }) => {
      const patch = profileIdentityPatch(value, initialIdentity)
      if (Object.keys(patch).length === 0) {
        return
      }

      const { error } = await authClient.updateUser(patch)
      if (error) throw new Error(errorMessage(error, t("Couldn't save")))
      // Clear the touched state but keep the defaults, so the form adopts the
      // refreshed session values once they arrive instead of flashing back.
      formApi.reset(value, { keepDefaultValues: true })
      void refreshAfterWrite("profile", media.refreshProfile)
    },
  })

  // Media (avatar, banner) applies as soon as it uploads; only the identity
  // fields go through the dialog's unified save bar.
  const identityDirty = useStore(form.store, (state) =>
    profileIdentityChanged(state.values, initialIdentity),
  )
  const identitySaving = useStore(form.store, (state) => state.isSubmitting)
  const identityValid = useStore(form.store, (state) => state.canSubmit)
  useSettingsSaveBar(form, {
    dirty: identityDirty,
    saving: identitySaving,
    valid: identityValid,
  })
  const saveAll = useSettingsSave((state) => state.saveAll)

  // A clickable region in the live profile preview. When the element already
  // has an image, clicking opens the change/remove menu; otherwise it opens the
  // file picker directly. `children` is the rendered element, `overlay` the
  // hover affordance.
  function editZone(args: {
    kind: MediaKind
    hasImage: boolean
    anchor: ReturnType<typeof useClickAnchor>
    className: string
    overlay: ReactNode
    children: ReactNode
  }) {
    const surface = cn(
      "group focus-visible:outline-accent focus-visible:outline-2 focus-visible:outline-offset-2",
      args.className,
    )
    if (args.hasImage) {
      return (
        <DropdownMenu
          open={args.anchor.open}
          onOpenChange={args.anchor.onOpenChange}
        >
          <DropdownMenuTrigger
            disabled={media.uploading}
            className={surface}
            onPointerDown={args.anchor.onTriggerPointerDown}
          >
            {args.children}
            {args.overlay}
          </DropdownMenuTrigger>
          {media.mediaMenu(args.kind)}
        </DropdownMenu>
      )
    }
    return (
      <button
        type="button"
        disabled={media.uploading}
        onClick={() => media.openFilePicker(args.kind)}
        className={surface}
      >
        {args.children}
        {args.overlay}
      </button>
    )
  }

  const identityTextFields: ReadonlyArray<IdentityTextFieldConfig> = [
    {
      autoComplete: "nickname",
      description: t("Shown instead of your username."),
      label: t("Display name"),
      name: "displayName",
      placeholder: t("Optional"),
      validate: validateDisplayName,
    },
    {
      autoComplete: "username",
      label: t("Username"),
      name: "username",
      required: true,
      ...(usernameManaged
        ? {
            description: oidcUsernameNote(providerName),
            disabled: true,
            // The provider picked it; nothing here can make it invalid.
            validate: () => undefined,
          }
        : {
            description: t("Your profile lives at /u/{username}.", {
              username: initialUsername,
            }),
            validate: validateUsername,
          }),
    },
  ]

  return (
    <>
      {media.inputs}

      <form
        onSubmit={(e) => {
          e.preventDefault()
          e.stopPropagation()
          // Enter saves through the save bar, like its Save button, so a
          // rejection shows there instead of failing silently.
          void saveAll()
        }}
      >
        <Section>
          <SectionContent className="flex flex-col gap-6 py-0">
            {/* Live profile preview — a miniature of the real profile header.
                Click the banner or avatar to change or remove it. */}
            <div>
              <form.Subscribe
                selector={(state) =>
                  [state.values.username, state.values.displayName] as const
                }
              >
                {([currentUsername, currentDisplayName]) => {
                  const normalizedIdentity = normalizeProfileIdentity({
                    username: currentUsername,
                    displayName: currentDisplayName,
                  })
                  const identityUser = {
                    id: userId,
                    username: normalizedIdentity.username || null,
                    displayName: normalizedIdentity.displayName || null,
                    image: media.profileImage || null,
                  }
                  const previewName = displayName(identityUser)
                  const avatar = userAvatar(identityUser)
                  const hasAvatar = !!avatar.src

                  return (
                    <div className="bg-surface-sunken ring-border/60 relative overflow-hidden rounded-lg ring-1">
                      {/* Full-width banner */}
                      {editZone({
                        kind: "banner",
                        hasImage: media.hasBanner,
                        anchor: media.bannerAnchor,
                        className: cn(
                          "relative block w-full",
                          PROFILE_BANNER_ASPECT_CLASS,
                        ),
                        overlay: BANNER_EDIT_OVERLAY,
                        children: media.hasBanner ? (
                          <UserBanner user={bannerUser} />
                        ) : (
                          // Fades out on hover so it doesn't collide with the
                          // centered pencil affordance.
                          <span className="text-foreground-faint absolute inset-0 flex items-center justify-center gap-1.5 text-xs opacity-100 transition-opacity group-hover:opacity-0">
                            <ImageIcon className="size-4" />
                            {t("Add banner")}
                          </span>
                        ),
                      })}

                      {/* Identity bar — avatar straddles the banner seam above */}
                      <div className="relative flex items-end gap-3 px-3 pb-3 sm:gap-4 sm:px-4">
                        {editZone({
                          kind: "avatar",
                          hasImage: hasAvatar,
                          anchor: media.avatarAnchor,
                          className:
                            "ring-background relative -mt-8 inline-flex size-16 shrink-0 overflow-hidden rounded-full ring-[3px] sm:-mt-12 sm:size-24 sm:ring-4",
                          overlay: CENTER_EDIT_OVERLAY,
                          children: (
                            <ProfileAvatarPreview
                              avatar={avatar}
                              previewName={previewName}
                              showImage={hasAvatar}
                            />
                          ),
                        })}
                        {/* The avatar's resting edit mark, on its lower
                            edge like the banner's. */}
                        <span
                          aria-hidden
                          className="ring-surface-sunken pointer-events-none absolute bottom-3 left-[52px] grid size-6 place-items-center rounded-full bg-black/70 text-white ring-2 sm:left-[84px] sm:size-7"
                        >
                          <CameraIcon className="size-3.5" />
                        </span>
                        <div className="min-w-0 flex-1 pb-0.5 pl-1.5">
                          <div className="text-foreground truncate text-base font-semibold sm:text-lg">
                            {previewName}
                          </div>
                          {normalizedIdentity.displayName ? (
                            <div className="text-foreground-faint truncate text-xs">
                              {normalizedIdentity.username}
                            </div>
                          ) : null}
                        </div>
                      </div>
                    </div>
                  )
                }}
              </form.Subscribe>
            </div>

            {media.error ? (
              <Callout tone="destructive" className="text-xs">
                <CircleAlertIcon />
                <span>{media.error}</span>
              </Callout>
            ) : null}

            {/* The two names sit side by side, under the preview they
                feed, instead of a narrow column with the panel empty
                beside it. */}
            <div className="grid gap-6 sm:grid-cols-2">
              {identityTextFields.map((config) => (
                <form.Field
                  key={config.name}
                  name={config.name}
                  validators={{
                    onChange: ({ value }) => config.validate(value),
                  }}
                >
                  {(field) => (
                    <ProfileTextField
                      field={field}
                      label={config.label}
                      autoComplete={config.autoComplete}
                      isSubmitting={form.state.isSubmitting}
                      submissionAttempts={form.state.submissionAttempts}
                      onChangeValue={config.onChangeValue}
                      description={config.description}
                      disabled={config.disabled}
                      placeholder={config.placeholder}
                      required={config.required}
                    />
                  )}
                </form.Field>
              ))}
            </div>
          </SectionContent>
        </Section>
      </form>
    </>
  )
}
