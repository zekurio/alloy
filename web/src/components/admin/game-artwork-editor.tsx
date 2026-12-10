import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { children, createSignal, createUniqueId, For, Show } from "solid-js"

import { ImageCropDialog } from "@/components/media/image-crop-dialog"
import type { CropMode } from "@/components/media/image-crop-utils"
import { Button } from "@/ui/components/button"
import { ImageIcon, Trash2Icon, UploadIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import {
  GAME_ASSET_FIELDS,
  GAME_ASSET_ROLES,
  type GameAssetRole,
} from "./admin-game-data"

/**
 * Crop frames matching the sizes the server renders each role to. The logo is
 * missing on purpose: it is a transparent wordmark of any aspect, which the
 * server fits rather than crops, so it uploads untouched.
 */
const ROLE_CROP_MODE = {
  hero: "gameHero",
  grid: "gameGrid",
  icon: "gameIcon",
  logo: null,
} satisfies Record<GameAssetRole, CropMode | null>

/**
 * The four artwork slots as one row of tiles, with the selected slot's actions
 * and sources underneath. Nothing here writes to the server: picks are handed
 * to the parent, which stages them until the dialog is saved.
 */
export function GameArtworkEditor(props: {
  /** The selected slot, owned by the parent so its sources can follow it. */
  role: GameAssetRole
  onRoleChange: (role: GameAssetRole) => void
  /** The image a slot would show once saved, staged changes included. */
  src: (role: GameAssetRole) => string | null
  /** Whether a slot differs from what is saved. */
  changed: (role: GameAssetRole) => boolean
  disabled?: boolean
  onFile: (role: GameAssetRole, file: File) => void
  onRemove: (role: GameAssetRole) => void
  /** More ways to fill the selected slot, e.g. the SteamGridDB options. */
  children?: JSX.Element
}) {
  const [cropping, setCropping] = createSignal<{
    role: GameAssetRole
    file: File
  } | null>(null)
  let input: HTMLInputElement | undefined
  // The one file input serves every slot; this is the slot it was opened for.
  let uploadRole: GameAssetRole = "grid"
  const headingId = createUniqueId()
  // Resolved once, so the selection handler can ask whether there is
  // anything to browse without building the children again.
  const sources = children(() => props.children)

  const openFilePicker = (target: GameAssetRole) => {
    uploadRole = target
    input?.click()
  }

  const selected = () => props.src(props.role)
  const disabled = () => props.disabled ?? false

  return (
    <div role="group" aria-labelledby={headingId} class="flex flex-col gap-2">
      <span id={headingId} class="text-sm leading-4 font-medium">
        {t("Artwork")}
      </span>
      <div class="grid grid-cols-4 gap-2">
        <For each={GAME_ASSET_ROLES}>
          {(item) => (
            <ArtworkTile
              label={GAME_ASSET_FIELDS[item].label}
              src={props.src(item)}
              changed={props.changed(item)}
              selected={item === props.role}
              disabled={disabled()}
              onSelect={() => {
                props.onRoleChange(item)
                // With nothing to browse, an empty slot has one possible next
                // step, so selecting it goes straight to the file picker.
                if (sources.toArray().length === 0 && !props.src(item)) {
                  openFilePicker(item)
                }
              }}
            />
          )}
        </For>
      </div>

      <div class="flex min-h-7 items-center justify-between gap-3">
        <span class="text-foreground-muted min-w-0 text-xs">
          {GAME_ASSET_FIELDS[props.role].description}
        </span>
        <div class="flex shrink-0 items-center gap-1.5">
          <Show when={selected()}>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled()}
              onClick={() => props.onRemove(props.role)}
            >
              <Trash2Icon />
              {t("Remove")}
            </Button>
          </Show>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={disabled()}
            onClick={() => openFilePicker(props.role)}
          >
            <UploadIcon />
            {selected() ? t("Replace") : t("Upload")}
          </Button>
        </div>
      </div>

      {sources()}

      <input
        ref={(element) => (input = element)}
        type="file"
        accept="image/jpeg,image/png,image/webp"
        class="hidden"
        onChange={(event) => {
          const file = event.currentTarget.files?.[0]
          event.currentTarget.value = ""
          if (!file) return
          const target = uploadRole
          if (ROLE_CROP_MODE[target]) setCropping({ role: target, file })
          else props.onFile(target, file)
        }}
      />
      <ImageCropDialog
        file={cropping()?.file ?? null}
        // Only roles with a crop mode ever open the dialog; the fallback keeps
        // it mounted (and animating out) once the pending crop clears.
        mode={ROLE_CROP_MODE[cropping()?.role ?? "grid"] ?? "gameGrid"}
        open={cropping() !== null}
        applying={false}
        onOpenChange={(open) => {
          if (!open) setCropping(null)
        }}
        onApply={async (result) => {
          const pending = cropping()
          if (!pending) return
          props.onFile(
            pending.role,
            new File([result.blob], pending.file.name, {
              type: result.blob.type,
            }),
          )
          setCropping(null)
        }}
      />
    </div>
  )
}

function ArtworkTile(props: {
  label: string
  src: string | null
  changed: boolean
  selected: boolean
  disabled: boolean
  onSelect: () => void
}) {
  return (
    <button
      type="button"
      aria-pressed={props.selected ? "true" : "false"}
      disabled={props.disabled}
      onClick={() => props.onSelect()}
      class={cn(
        "flex min-w-0 flex-col gap-1.5 rounded-lg border p-1.5 text-left",
        "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
        "focus-visible:ring-ring focus-visible:ring-offset-background focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-none",
        "disabled:pointer-events-none disabled:opacity-60",
        props.selected
          ? "border-accent-border bg-surface-raised text-foreground"
          : "border-border text-foreground-muted hover:border-border-strong hover:text-foreground",
      )}
    >
      <span
        class={cn(
          "bg-surface-sunken flex h-14 items-center justify-center overflow-hidden rounded-md sm:h-16",
          // An empty slot reads as an outline waiting to be filled.
          props.src ? null : "border-border-strong border border-dashed",
        )}
      >
        <Show
          when={props.src}
          fallback={
            <ImageIcon
              class="text-foreground-faint size-4"
              aria-hidden="true"
            />
          }
        >
          {(src) => (
            <img
              src={src()}
              alt=""
              class="block max-h-full max-w-full object-contain"
            />
          )}
        </Show>
      </span>
      <span class="flex min-w-0 items-center gap-1.5 px-0.5 text-xs leading-4 font-semibold">
        <span class="truncate">{props.label}</span>
        <Show when={props.changed}>
          <span
            title={t("Unsaved")}
            class="bg-accent size-1.5 shrink-0 rounded-full"
          >
            <span class="sr-only">{t("Unsaved")}</span>
          </span>
        </Show>
      </span>
    </button>
  )
}
