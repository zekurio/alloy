import { tp } from "@alloy/i18n"
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "@alloy/ui/components/avatar"
import { GameIcon } from "@alloy/ui/components/game-icon"
import { isPlainPrimaryClick } from "@alloy/ui/lib/link-click"
import { cn } from "@alloy/ui/lib/utils"
import type {
  ComponentProps,
  MouseEvent,
  MouseEventHandler,
  ReactNode,
} from "react"

import { ClipCardThumb } from "./clip-card-thumb"

// `auto` sizes a lazy image from its laid-out width where browsers support
// it; the others use the list after it. Grid columns are 300-600 px wide from
// md up and span the screen below; the compact row's thumbnail is 7rem.
const GRID_THUMBNAIL_SIZES = "auto, (min-width: 768px) 480px, 100vw"
const COMPACT_THUMBNAIL_SIZES = "auto, 112px"

/**
 * The formatted view count and the number that picks its plural. Cards that
 * replace the stats row with `metaContent` can leave both out.
 */
type ClipCardViews =
  | { views: string; viewCount: number }
  | { views?: undefined; viewCount?: undefined }

type ClipCardProps = ComponentProps<"article"> &
  ClipCardViews & {
    imageAspectRatio?: number
    title: string
    titleContent?: ReactNode
    /** Omit for cards without an owner, such as local library entries. */
    author?: string
    authorImage?: string | null
    authorAvatarBg?: string
    authorAvatarFg?: string
    authorHref?: string | null
    renderAuthorLink?: ClipCardLabelLinkRenderer
    game: string
    gameIcon?: string | null
    gameHref?: string | null
    renderGameLink?: ClipCardLabelLinkRenderer
    postedAt?: string
    /** Replaces the views and posted-at row. */
    metaContent?: ReactNode
    /** Formatted length, shown over the thumbnail's corner. */
    duration?: string
    /** Status shown over the thumbnail's top-left corner, such as "Unlisted". */
    thumbnailTag?: ReactNode
    thumbnail?: string
    /** Resized copies of `thumbnail`; never applied to the fallback. */
    thumbnailSrcSet?: string
    thumbnailFallback?: string
    thumbnailBlurHash?: string | null
    thumbnailFallbackBlurHash?: string | null
    fallbackSeed?: string | number
    streamUrl?: string
    /** Window within `streamUrl` that represents the clip preview. */
    streamRange?: { start: number; end: number }
    /** When set, the thumbnail becomes a button that fires this handler. */
    onThumbnailClick?: () => void
    /** When set, the title becomes a button that fires this handler. */
    onTitleClick?: () => void
    /**
     * The clip's permalink. With the click handlers set, the thumbnail and
     * title become links to it instead of buttons: plain primary clicks run
     * the handlers, while middle-click, modified clicks and the context menu
     * act on the link.
     */
    href?: string
    /** Fires on hover/focus/press so callers can warm data before open. */
    onThumbnailIntent?: () => void
    /** Fires on hover/focus/press over the title so callers can warm data. */
    onTitleIntent?: () => void
    /** Fires when hover-preview video playback is rejected by the browser. */
    onPreviewError?: (cause: unknown) => void
    /** Accessible label for the thumbnail button. */
    thumbnailLabel?: string
    /** Accessible label for the title button. */
    titleLabel?: string
    metaVariant?: "default" | "gallery" | "compact"
  }

type ClipCardLabelLinkProps = {
  href?: string
  className: string
  children: ReactNode
  onClick: MouseEventHandler<HTMLAnchorElement>
  ariaLabel?: string
}

type ClipCardLabelLinkRenderer = (props: ClipCardLabelLinkProps) => ReactNode

function ClipCard({
  imageAspectRatio,
  className,
  title,
  titleContent,
  author,
  authorImage,
  authorAvatarBg,
  authorAvatarFg,
  authorHref,
  renderAuthorLink,
  game,
  gameIcon,
  gameHref,
  renderGameLink,
  views,
  viewCount,
  postedAt,
  metaContent,
  duration,
  thumbnailTag,
  thumbnail,
  thumbnailSrcSet,
  thumbnailFallback,
  thumbnailBlurHash,
  thumbnailFallbackBlurHash,
  fallbackSeed,
  streamUrl,
  streamRange,
  onThumbnailClick,
  onTitleClick,
  href,
  onThumbnailIntent,
  onTitleIntent,
  onPreviewError,
  thumbnailLabel,
  titleLabel,
  metaVariant = "default",
  ...props
}: ClipCardProps) {
  const titleButton = (
    <ClipCardTitleButton
      title={title}
      label={titleLabel}
      href={href}
      onClick={onTitleClick}
      onIntent={onTitleIntent}
    >
      {titleContent ?? title}
    </ClipCardTitleButton>
  )
  const smallAuthor = author ? (
    <>
      <ClipCardAvatar
        author={author}
        authorImage={authorImage}
        authorAvatarBg={authorAvatarBg}
        authorAvatarFg={authorAvatarFg}
        href={authorHref}
        renderLink={renderAuthorLink}
        size="sm"
        className="flex size-5 shrink-0"
      />
      <AuthorLabel
        author={author}
        href={authorHref}
        renderLink={renderAuthorLink}
      />
    </>
  ) : null
  const gameLabel = game ? (
    <GameLabel
      game={game}
      icon={gameIcon}
      href={gameHref}
      renderLink={renderGameLink}
    />
  ) : null
  const gallery = metaVariant === "gallery"
  const compact = metaVariant === "compact"
  const showAttributionRow = Boolean(author || game)
  const viewsLabel =
    views === undefined ? null : `${views} ${tp(viewCount, "view", "views")}`
  const attributionContent = (
    <>
      {smallAuthor ? (
        <span className="flex min-w-0 shrink items-center gap-1.5 overflow-hidden">
          {smallAuthor}
        </span>
      ) : null}
      {smallAuthor && gameLabel ? (
        <MetaSeparator className="text-foreground-faint" />
      ) : null}
      {gameLabel}
    </>
  )
  const attributionRow = (
    <div className="text-foreground-muted flex max-w-full min-w-0 items-center gap-1.5 text-sm leading-5">
      {attributionContent}
    </div>
  )

  return (
    <article
      data-slot="clip-card"
      data-gallery={gallery || undefined}
      data-compact={compact || undefined}
      className={cn(
        "group/clip-card relative flex flex-col",
        gallery ? "overflow-hidden rounded-lg" : "gap-2.5",
        compact && "grid grid-cols-[7rem_minmax(0,1fr)] items-stretch gap-3",
        className,
      )}
      {...props}
    >
      <div
        className={cn(
          gallery ? "relative flex" : "relative",
          !gallery &&
            !compact &&
            "-mx-[var(--app-content-padding,0.75rem)] md:mx-0",
          compact &&
            "flex min-w-0 overflow-hidden rounded-md after:pointer-events-none after:absolute after:inset-0 after:rounded-[inherit] after:ring-1 after:ring-white/10 after:ring-inset",
        )}
      >
        <ClipCardThumb
          imageAspectRatio={compact ? 16 / 9 : imageAspectRatio}
          title={title}
          thumbnail={thumbnail}
          thumbnailSrcSet={thumbnailSrcSet}
          thumbnailSizes={
            compact ? COMPACT_THUMBNAIL_SIZES : GRID_THUMBNAIL_SIZES
          }
          thumbnailFallback={thumbnailFallback}
          thumbnailBlurHash={thumbnailBlurHash}
          thumbnailFallbackBlurHash={thumbnailFallbackBlurHash}
          fallbackSeed={fallbackSeed ?? game}
          streamUrl={streamUrl}
          streamRange={streamRange}
          onClick={onThumbnailClick}
          href={href}
          onIntent={onThumbnailIntent}
          onPreviewError={onPreviewError}
          label={thumbnailLabel ?? title}
          badge={duration}
          tag={thumbnailTag}
        />
      </div>
      {compact ? (
        <div className="flex min-w-0 flex-1 flex-col gap-1 py-0.5">
          <div className="text-foreground line-clamp-2 text-sm leading-5 font-semibold">
            {titleButton}
          </div>
          {/* One meta line pinned to the thumbnail's lower edge, so every row
              lines up: who and which game. The narrow column leaves the date
              to the clip itself rather than cutting the game short. */}
          <div className="text-foreground-dim flex min-w-0 items-center gap-1.5 overflow-hidden text-xs leading-4 whitespace-nowrap">
            {metaContent ?? (
              <>
                {author ? (
                  <span className="text-foreground-muted flex max-w-[50%] shrink-0 items-center gap-1.5 overflow-hidden">
                    <ClipCardAvatar
                      author={author}
                      authorImage={authorImage}
                      authorAvatarBg={authorAvatarBg}
                      authorAvatarFg={authorAvatarFg}
                      href={authorHref}
                      renderLink={renderAuthorLink}
                      size="sm"
                      className="flex size-5 shrink-0"
                    />
                    <AuthorLabel
                      author={author}
                      href={authorHref}
                      renderLink={renderAuthorLink}
                    />
                  </span>
                ) : null}
                {author && gameLabel ? (
                  <MetaSeparator className="text-foreground-faint" />
                ) : null}
                {gameLabel ? (
                  <span className="flex min-w-0 shrink items-center overflow-hidden">
                    {gameLabel}
                  </span>
                ) : null}
              </>
            )}
          </div>
        </div>
      ) : gallery ? (
        <div className="pointer-events-none invisible absolute inset-x-0 bottom-0 z-10 flex flex-col gap-1 bg-gradient-to-t from-black/95 via-black/70 to-transparent px-3 pt-10 pb-3 text-white opacity-0 transition-opacity duration-150 group-hover/clip-card:visible group-hover/clip-card:opacity-100 group-has-[:focus-visible]/clip-card:visible group-has-[:focus-visible]/clip-card:opacity-100 motion-reduce:transition-none [&_a]:pointer-events-auto [&_button]:pointer-events-auto">
          <div className="truncate text-sm leading-5 font-semibold">
            {titleButton}
          </div>
          {showAttributionRow ? (
            <div className="flex min-w-0 items-center gap-2 text-xs">
              {smallAuthor ? (
                <span className="flex min-w-0 items-center gap-1.5 overflow-hidden">
                  {smallAuthor}
                </span>
              ) : null}
              {smallAuthor && gameLabel ? (
                <MetaSeparator className="text-white/50" />
              ) : null}
              {gameLabel}
            </div>
          ) : null}
          <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs leading-4 text-white/70 [&_span]:text-inherit">
            {metaContent ?? (
              <ClipCardStats views={viewsLabel} postedAt={postedAt} />
            )}
          </div>
        </div>
      ) : (
        // Every grid card shares one flush-left stack: the title, then who,
        // which game and when. A scoped page drops the author or game
        // without moving anything else.
        <div className="flex min-w-0 flex-col gap-1">
          <div className="text-foreground text-md truncate leading-5 font-semibold tracking-[-0.01em]">
            {titleButton}
          </div>
          {metaContent ? (
            <>
              {showAttributionRow ? attributionRow : null}
              <div className="text-foreground-faint flex max-w-full min-w-0 items-center gap-1.5 text-[13px] leading-5 tabular-nums">
                {metaContent}
              </div>
            </>
          ) : (
            // Who, which game and when share one line. View counts stay on
            // the clip page, where they mean something.
            <div className="text-foreground-muted flex max-w-full min-w-0 items-center gap-1.5 text-sm leading-5">
              {attributionContent}
              {showAttributionRow && postedAt ? (
                <MetaSeparator className="text-foreground-faint" />
              ) : null}
              {postedAt ? (
                <span className="text-foreground-faint shrink-0 whitespace-nowrap">
                  {postedAt}
                </span>
              ) : null}
              {viewsLabel ? (
                <span className="sr-only">{viewsLabel}</span>
              ) : null}
            </div>
          )}
        </div>
      )}
    </article>
  )
}

/** Default meta row: "12 views · 3 days ago", skipping whichever is absent. */
function ClipCardStats({
  views,
  postedAt,
  postedAtClassName,
}: {
  views: string | null
  postedAt: string | undefined
  postedAtClassName?: string
}) {
  return (
    <>
      {views ? <span className="shrink-0">{views}</span> : null}
      {views && postedAt ? <MetaSeparator /> : null}
      {postedAt ? <span className={postedAtClassName}>{postedAt}</span> : null}
    </>
  )
}

function MetaSeparator({ className }: { className?: string }) {
  return (
    <span aria-hidden="true" className={cn("shrink-0", className)}>
      ·
    </span>
  )
}

/**
 * Renders a label through the caller's router link, a plain anchor, or
 * nothing when the label has no destination.
 */
function renderLabelLink(
  renderLink: ClipCardLabelLinkRenderer | undefined,
  href: string | null | undefined,
  link: Pick<ClipCardLabelLinkProps, "className" | "children" | "ariaLabel">,
): ReactNode {
  if (renderLink) {
    return renderLink({
      ...link,
      href: href ?? undefined,
      onClick: stopLabelLinkPropagation,
    })
  }
  if (!href) return null
  return (
    <a
      href={href}
      aria-label={link.ariaLabel}
      onClick={stopLabelLinkPropagation}
      className={link.className}
    >
      {link.children}
    </a>
  )
}

function AuthorLabel({
  author,
  href,
  renderLink,
}: {
  author: string
  href: string | null | undefined
  renderLink: ClipCardLabelLinkRenderer | undefined
}) {
  const className = cn(
    "min-w-0 shrink truncate leading-5 font-medium text-foreground-muted group-data-[gallery=true]/clip-card:text-white/85",
    href &&
      "hover:underline focus-visible:underline focus-visible:outline-none",
  )
  return (
    renderLabelLink(renderLink, href, { className, children: author }) ?? (
      <span className={className}>{author}</span>
    )
  )
}

function ClipCardAvatar({
  author,
  authorImage,
  authorAvatarBg,
  authorAvatarFg,
  href,
  renderLink,
  className,
  size = "lg",
}: {
  author: string
  authorImage: string | null | undefined
  authorAvatarBg: string | undefined
  authorAvatarFg: string | undefined
  href: string | null | undefined
  renderLink: ClipCardLabelLinkRenderer | undefined
  className?: string
  size?: "sm" | "lg"
}) {
  const avatarStyle = {
    background: authorAvatarBg,
    color: authorAvatarFg,
  }

  const avatar = (
    <Avatar aria-hidden size={size} className={className} style={avatarStyle}>
      {authorImage ? <AvatarImage src={authorImage} alt="" /> : null}
      <AvatarFallback style={avatarStyle} />
    </Avatar>
  )

  const linkClassName = cn(
    className,
    "rounded-full focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background focus-visible:outline-none",
  )

  return (
    renderLabelLink(renderLink, href, {
      className: linkClassName,
      ariaLabel: author,
      children: avatar,
    }) ?? avatar
  )
}

function ClipCardTitleButton({
  title,
  label,
  href,
  onClick,
  onIntent,
  children,
}: {
  title: string
  label: string | undefined
  href: string | undefined
  onClick: (() => void) | undefined
  onIntent: (() => void) | undefined
  children: ReactNode
}) {
  if (!onClick) return children

  const className =
    "block max-w-full truncate text-left hover:underline focus-visible:underline focus-visible:outline-none group-data-[compact=true]/clip-card:line-clamp-2 group-data-[compact=true]/clip-card:whitespace-normal"

  if (href) {
    return (
      <a
        href={href}
        aria-label={label ?? title}
        className={className}
        onClick={(event) => {
          if (!isPlainPrimaryClick(event)) return
          event.preventDefault()
          onClick()
        }}
        onPointerEnter={onIntent}
        onFocus={onIntent}
      >
        {children}
      </a>
    )
  }

  return (
    <button
      type="button"
      aria-label={label ?? title}
      className={className}
      onClick={onClick}
      onPointerEnter={onIntent}
      onFocus={onIntent}
    >
      {children}
    </button>
  )
}

function GameLabel({
  game,
  icon,
  href,
  renderLink,
}: {
  game: string
  icon: string | null | undefined
  href: string | null | undefined
  renderLink: ClipCardLabelLinkRenderer | undefined
}) {
  const className = cn(
    "inline-flex min-w-0 items-center gap-1.5 truncate leading-5 text-foreground-dim hover:text-foreground group-data-[gallery=true]/clip-card:text-white/85 group-data-[compact=true]/clip-card:text-foreground-muted",
    href &&
      "hover:underline focus-visible:underline focus-visible:outline-none",
  )
  const content = (
    <>
      <GameIcon src={icon} name={game} />
      <span className="truncate">{game}</span>
    </>
  )
  return (
    renderLabelLink(renderLink, href, { className, children: content }) ?? (
      <span className={className}>{content}</span>
    )
  )
}

function stopLabelLinkPropagation(event: MouseEvent<HTMLAnchorElement>) {
  event.stopPropagation()
}

export { ClipCard, type ClipCardLabelLinkRenderer }
