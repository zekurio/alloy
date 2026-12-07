import type { GameDetail } from "@alloy/api"
import { t, tp } from "@alloy/i18n"
import { MediaPlaceholder } from "@alloy/ui/components/media-placeholder"
import { cn } from "@alloy/ui/lib/utils"
import { Link } from "@tanstack/react-router"
import { ChevronLeftIcon } from "lucide-react"
import { useCallback, useState } from "react"

import { GameLogo } from "@/components/game/game-logo"
import { APP_BANNER_HEIGHT_CLASS } from "@/lib/banner-layout"
import { gameDisplayName } from "@/lib/game-display-name"
import { formatCount } from "@/lib/number-format"

function releaseYear(releaseDate: string | null): number | null {
  if (!releaseDate) return null
  const year = new Date(releaseDate).getUTCFullYear()
  return Number.isFinite(year) ? year : null
}

export function GameHeader({ game }: { game: GameDetail }) {
  return (
    <header className="w-full min-w-0">
      <GameHeroBanner game={game} />
    </header>
  )
}

function GameHeroBanner({ game }: { game: GameDetail }) {
  // Image URLs that failed to load, so a game with new artwork retries it.
  const [failedUrls, setFailedUrls] = useState<readonly string[]>([])
  const headerUrl =
    game.heroUrl && !failedUrls.includes(game.heroUrl) ? game.heroUrl : null
  const logoUrl =
    game.logoUrl && !failedUrls.includes(game.logoUrl) ? game.logoUrl : null
  const year = releaseYear(game.releaseDate)
  const name = gameDisplayName(game)
  const onImageError = useCallback((url: string) => {
    setFailedUrls((previous) =>
      previous.includes(url) ? previous : [...previous, url],
    )
  }, [])

  return (
    <section
      className={cn(
        "bg-surface-raised relative w-full overflow-hidden",
        APP_BANNER_HEIGHT_CLASS,
      )}
    >
      <MediaPlaceholder
        seed={game.slug ?? game.id}
        blurHash={game.heroBlurHash ?? game.gridBlurHash}
      />
      {headerUrl ? (
        <img
          src={headerUrl}
          alt=""
          aria-hidden
          className="absolute inset-0 size-full object-cover"
          decoding="async"
          onError={() => onImageError(headerUrl)}
        />
      ) : null}
      <div
        aria-hidden
        // Dark themes fade the hero into the page itself so no seam shows
        // above the toolbar; light ones keep a dark scrim under white text.
        className="dark:from-background dark:via-background/60 absolute inset-x-0 bottom-0 h-2/3 bg-gradient-to-t from-black/90 via-black/50 to-transparent"
      />
      {/* Shades the corner behind the logo and stats, so they hold up over
          bright key art. */}
      <div
        aria-hidden
        className="absolute inset-y-0 left-0 w-2/3 bg-gradient-to-r from-black/60 via-black/25 to-transparent"
      />
      {/* A matching edge on the right, so key art with dark bands reads as
          framed rather than letterboxed. */}
      <div
        aria-hidden
        className="absolute inset-y-0 right-0 w-1/4 bg-gradient-to-l from-black/45 to-transparent"
      />

      {/* Says where this page sits and leads back to the catalog, without
          relying on the header's history arrows. */}
      <Link
        to="/games"
        className={cn(
          "absolute top-4 left-[var(--app-content-padding)] z-10 inline-flex h-8 items-center gap-1 rounded-full bg-black/50 pr-3 pl-2 text-sm font-medium text-white/85 backdrop-blur-md",
          "transition-colors hover:bg-black/65 hover:text-white focus-visible:ring-2 focus-visible:ring-white/70 focus-visible:outline-none",
        )}
      >
        <ChevronLeftIcon aria-hidden className="size-4" />
        {t("Games")}
      </Link>

      <div className="absolute inset-x-0 bottom-0 flex items-end gap-3 px-[var(--app-content-padding)] pb-7 sm:gap-4">
        <div className="flex min-w-0 flex-1 flex-col gap-3">
          <div className="flex min-w-0 items-center gap-3">
            {logoUrl ? (
              <GameLogo
                src={logoUrl}
                name={name}
                variant="header"
                onError={() => onImageError(logoUrl)}
              />
            ) : (
              <h1
                className={cn(
                  "font-display min-w-0 truncate text-2xl text-white",
                  "drop-shadow-[0_2px_12px_oklch(0_0_0_/_0.65)] max-sm:text-xl sm:text-3xl",
                )}
              >
                {name}
              </h1>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[15px] font-medium text-white/80 drop-shadow-[0_1px_6px_oklch(0_0_0_/_0.6)]">
            {/* The logo art shows the name as artwork; the heading carries it
                for assistive tech, so the page title never depends on an
                image and the name isn't printed twice. */}
            {logoUrl ? <h1 className="sr-only">{name}</h1> : null}
            <HeroStat
              value={game.clipCount}
              label={tp(game.clipCount, "post", "posts")}
            />
            {year !== null ? (
              <>
                <HeroDot />
                <span>
                  {t("Released")} {year}
                </span>
              </>
            ) : null}
          </div>
        </div>
      </div>
    </section>
  )
}

function HeroStat({ value, label }: { value: number; label: string }) {
  return (
    <span className="inline-flex items-baseline gap-1">
      <span className="tabular-nums">{formatCount(value)}</span>
      <span>{label}</span>
    </span>
  )
}

function HeroDot() {
  return <span className="text-white/45">{"·"}</span>
}
