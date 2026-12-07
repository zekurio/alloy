import { t, tp } from "@alloy/i18n"
import { MediaPlaceholder } from "@alloy/ui/components/media-placeholder"
import { useImageLoaded } from "@alloy/ui/hooks/use-image-loaded"
import { cn } from "@alloy/ui/lib/utils"
import { Link } from "@tanstack/react-router"
import { useState } from "react"

import { gameDisplayName } from "@/lib/game-display-name"
import { formatCount } from "@/lib/number-format"

import { GameLogo } from "./game-logo"

type GameCardData = {
  id: string
  name: string
  slug: string | null
  heroUrl: string | null
  heroBlurHash: string | null
  gridBlurHash: string | null
  logoUrl: string | null
  /** Public posts for the game; shown under the banner when present. */
  clipCount?: number
}

type GameCardLink =
  | { kind: "game"; slug: string }
  | { kind: "user-clips"; username: string; slug: string }

type GameCardProps = {
  game: GameCardData
  link?: GameCardLink
  className?: string
}

function GameCardBody({ game, name }: { game: GameCardData; name: string }) {
  const hero = useImageLoaded(game.heroUrl)
  // Scoped to the URL, so a card reused for another game retries its logo.
  const [failedLogoUrl, setFailedLogoUrl] = useState<string | null>(null)
  const heroSrc = hero.status === "error" ? null : game.heroUrl
  const logoSrc =
    game.logoUrl && failedLogoUrl !== game.logoUrl ? game.logoUrl : null

  return (
    <>
      {/* Anything painted under the hero tints its antialiased corner pixels,
          so the placeholder only stays until the hero covers it. */}
      {hero.loaded ? null : (
        <MediaPlaceholder
          seed={game.slug ?? game.id}
          blurHash={game.heroBlurHash ?? game.gridBlurHash}
        />
      )}
      {heroSrc ? (
        <img
          ref={hero.ref}
          src={heroSrc}
          alt=""
          aria-hidden
          className="absolute inset-0 size-full object-cover"
          loading="lazy"
          decoding="async"
          onLoad={hero.markLoaded}
          onError={hero.markError}
        />
      ) : null}
      <div
        aria-hidden
        className="absolute inset-0 bg-gradient-to-t from-black/70 via-black/25 to-black/15"
      />
      <div className="absolute inset-0 flex items-center justify-center p-4">
        {logoSrc ? (
          <GameLogo
            src={logoSrc}
            name={name}
            variant="card"
            loading="lazy"
            onError={() => setFailedLogoUrl(logoSrc)}
          />
        ) : (
          <span
            className={cn(
              "px-2 text-center text-lg font-semibold tracking-[-0.02em] text-white",
              "line-clamp-2 drop-shadow-[0_2px_12px_oklch(0_0_0_/_0.65)] sm:text-xl",
            )}
          >
            {name}
          </span>
        )}
      </div>
    </>
  )
}

export function GameCard({ game, link, className }: GameCardProps) {
  const name = gameDisplayName(game)
  const surface = cn(
    "group/game-card flex min-w-0 flex-col gap-2.5 rounded-lg",
    "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-4 focus-visible:ring-offset-background focus-visible:outline-none",
    className,
  )
  const content = (
    <>
      <div
        className={cn(
          "relative isolate aspect-video overflow-hidden rounded-lg",
          "ring-1 ring-white/[0.1] ring-inset",
        )}
      >
        <GameCardBody game={game} name={name} />
        <span
          aria-hidden
          className="pointer-events-none absolute inset-0 rounded-[inherit] ring-1 ring-white/10 transition-[box-shadow] duration-[var(--duration-fast)] ease-[var(--ease-out)] ring-inset group-hover/game-card:ring-2 group-hover/game-card:ring-white/35"
        />
      </div>
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-foreground text-md truncate leading-5 font-semibold tracking-[-0.01em]">
          {name}
        </span>
        {game.clipCount !== undefined ? (
          <span className="text-foreground-faint text-sm leading-5 tabular-nums">
            {tp(game.clipCount, "{count} post", "{count} posts", {
              count: formatCount(game.clipCount),
            })}
          </span>
        ) : null}
      </div>
    </>
  )

  if (link?.kind === "game") {
    return (
      <Link
        to="/games/$gameId"
        params={{ gameId: link.slug }}
        aria-label={name}
        className={surface}
      >
        {content}
      </Link>
    )
  }

  if (link?.kind === "user-clips") {
    return (
      <Link
        to="/u/$username/all"
        params={{ username: link.username }}
        search={{ game: link.slug }}
        aria-label={t("Show clips for {game}", { game: name })}
        className={surface}
      >
        {content}
      </Link>
    )
  }

  return (
    <article className={surface} aria-label={name}>
      {content}
    </article>
  )
}
