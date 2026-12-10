import { t } from "@alloy/i18n"
import { createMemo, Errored, For, Loading, Repeat, Show } from "solid-js"

import type { AdminSteamGridDBAsset } from "@/api/schema.gen"
import { errorMessage } from "@/lib/error-message"
import { Callout } from "@/ui/components/callout"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { Skeleton } from "@/ui/components/skeleton"
import { useImageLoaded } from "@/ui/hooks/use-image-loaded"
import { CheckIcon, CircleAlertIcon, ImageOffIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import {
  GAME_ASSET_FIELDS,
  getAdminGameArtwork,
  type GameAssetRole,
} from "./admin-game-data"

/**
 * The SteamGridDB options for one artwork slot. Picking is read-only here: the
 * parent stages the asset and writes it when the dialog is saved.
 */
export function SteamGridDBArtworkGrid(props: {
  gameId: string
  role: GameAssetRole
  /** The URL the slot would hold once saved, if it is a SteamGridDB one. */
  selectedUrl: string | null
  disabled?: boolean
  onPick: (asset: AdminSteamGridDBAsset) => void
}) {
  return (
    // A new slot shows its skeleton rather than the previous slot's options.
    <Loading
      on={props.role}
      fallback={<ArtworkSkeletonGrid role={props.role} />}
    >
      <Errored fallback={artworkErrorView}>
        <ArtworkOptions
          gameId={props.gameId}
          role={props.role}
          selectedUrl={props.selectedUrl}
          disabled={props.disabled ?? false}
          onPick={props.onPick}
        />
      </Errored>
    </Loading>
  )
}

/** The `<Errored>` fallback; kept outside the component so it isn't remade. */
function artworkErrorView(error: () => unknown, reset: () => void) {
  return (
    <Callout tone="destructive">
      <CircleAlertIcon aria-hidden="true" />
      <div class="flex min-w-0 flex-col gap-2">
        <span>
          {errorMessage(error(), t("Couldn't load SteamGridDB artwork"))}
        </span>
        <FeedbackButton
          type="button"
          variant="outline"
          size="sm"
          class="self-start"
          state="idle"
          pendingLabel={t("Loading…")}
          onClick={() => reset()}
        >
          {t("Try again")}
        </FeedbackButton>
      </div>
    </Callout>
  )
}

function ArtworkOptions(props: {
  gameId: string
  role: GameAssetRole
  selectedUrl: string | null
  disabled: boolean
  onPick: (asset: AdminSteamGridDBAsset) => void
}) {
  const artwork = createMemo(() =>
    getAdminGameArtwork(props.gameId, props.role),
  )
  const label = () => GAME_ASSET_FIELDS[props.role].label

  return (
    <Show
      when={artwork().items.length > 0}
      fallback={
        <p class="text-foreground-muted text-sm">
          {t("No {label} artwork on SteamGridDB.", { label: label() })}
        </p>
      }
    >
      <ul
        aria-label={t("SteamGridDB artwork")}
        class={cn("grid gap-2", TILE_COLUMNS[props.role])}
      >
        <For each={artwork().items} keyed={(asset) => asset.id}>
          {(asset) => (
            <ArtworkOption
              asset={asset()}
              role={props.role}
              selected={props.selectedUrl === asset().url}
              disabled={props.disabled}
              onPick={() => props.onPick(asset())}
            />
          )}
        </For>
      </ul>
    </Show>
  )
}

/**
 * Tile frames follow the shapes the server renders each slot to, so a hero
 * option reads as a banner and a grid option as a cover before it is picked.
 */
const TILE_ASPECT = {
  grid: "aspect-[3/4]",
  hero: "aspect-[96/31]",
  logo: "aspect-[5/2]",
  icon: "aspect-square",
} satisfies Record<GameAssetRole, string>

/** Wide frames need fewer, larger tiles to stay legible. */
const TILE_COLUMNS = {
  grid: "grid-cols-4 sm:grid-cols-6",
  hero: "grid-cols-2 sm:grid-cols-3",
  logo: "grid-cols-3 sm:grid-cols-4",
  icon: "grid-cols-5 sm:grid-cols-8",
} satisfies Record<GameAssetRole, string>

const SKELETON_TILES = 12

function ArtworkSkeletonGrid(props: { role: GameAssetRole }) {
  return (
    <div class={cn("grid gap-2", TILE_COLUMNS[props.role])} aria-busy="true">
      <span role="status" class="sr-only">
        {t("Loading…")}
      </span>
      <Repeat count={SKELETON_TILES}>
        {() => <Skeleton class={cn("w-full", TILE_ASPECT[props.role])} />}
      </Repeat>
    </div>
  )
}

function ArtworkOption(props: {
  asset: AdminSteamGridDBAsset
  role: GameAssetRole
  selected: boolean
  disabled: boolean
  onPick: () => void
}) {
  const label = () => GAME_ASSET_FIELDS[props.role].label
  // SteamGridDB thumbnails are much smaller than the image that gets applied;
  // logos and icons have no thumbnail, so the full image stands in.
  const src = () => props.asset.thumb ?? props.asset.url
  const image = useImageLoaded(src)
  // Near-identical options are common, and SGDB's own style/pixel metadata is
  // what tells them apart — so it belongs on hover rather than in the grid.
  const details = () =>
    [
      props.asset.style,
      props.asset.width && props.asset.height
        ? `${props.asset.width}×${props.asset.height}`
        : null,
    ]
      .filter(Boolean)
      .join(" · ")

  return (
    <li>
      <button
        type="button"
        title={details() || label()}
        aria-label={t("Use this {label} artwork", { label: label() })}
        aria-pressed={props.selected ? "true" : "false"}
        disabled={props.disabled}
        onClick={() => props.onPick()}
        class={cn(
          "group relative block w-full overflow-hidden rounded-md border",
          "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
          "focus-visible:ring-ring focus-visible:ring-offset-background focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-none",
          "disabled:pointer-events-none disabled:opacity-60",
          props.selected
            ? "border-accent-border"
            : "border-border hover:border-border-strong",
        )}
      >
        <span
          class={cn(
            "bg-surface-sunken flex items-center justify-center",
            TILE_ASPECT[props.role],
          )}
        >
          <Show
            when={image.status() !== "error"}
            fallback={
              <ImageOffIcon
                class="text-foreground-faint size-4"
                aria-hidden="true"
              />
            }
          >
            <img
              ref={image.ref}
              src={src()}
              alt=""
              loading="lazy"
              onLoad={() => image.markLoaded()}
              onError={() => image.markError()}
              class="block size-full object-contain"
            />
          </Show>
        </span>
        <Show when={props.selected}>
          <span class="bg-accent text-accent-foreground absolute top-1 right-1 flex size-5 items-center justify-center rounded-full">
            <CheckIcon class="size-3" aria-hidden="true" />
          </span>
        </Show>
      </button>
    </li>
  )
}
