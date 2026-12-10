import type { JSX } from "@solidjs/web"
import { omit, Show } from "solid-js"

import { cn } from "@/ui/lib/utils"

interface AlloyLogoProps extends JSX.HTMLAttributes<HTMLSpanElement> {
  size?: number
  showText?: boolean
  textClassName?: string
  spacing?: number
}

function AlloyLogo(props: AlloyLogoProps) {
  const rest = omit(
    props,
    "size",
    "showText",
    "textClassName",
    "spacing",
    "class",
  )
  const size = () => props.size ?? 40

  return (
    <Show
      when={props.showText}
      fallback={<AlloyLogoMark size={size()} class={props.class} {...rest} />}
    >
      <span
        class={cn("inline-flex items-center leading-none", props.class)}
        style={{ gap: `${props.spacing ?? 10}px` }}
        {...rest}
      >
        <AlloyLogoMark size={size()} />
        <span
          class={cn(
            "inline-flex items-center font-extrabold tracking-[-0.035em] text-foreground",
            props.textClassName,
          )}
          style={{
            "font-size": `${Math.round(size() * 0.72)}px`,
            "font-stretch": "125%",
            "line-height": `${size()}px`,
          }}
        >
          {"alloy"}
        </span>
      </span>
    </Show>
  )
}

// Glyph only, tinted with the theme accent; public/logo.svg adds a backdrop
// for icon contexts.
function AlloyLogoMark(
  props: JSX.HTMLAttributes<HTMLSpanElement> & { size?: number },
) {
  const rest = omit(props, "size", "class", "style")
  const size = () => `${props.size ?? 40}px`

  return (
    <span
      role="img"
      aria-label={"alloy"}
      class={cn("block shrink-0 text-accent select-none", props.class)}
      style={{
        width: size(),
        height: size(),
        ...styleObject(props.style),
      }}
      {...rest}
    >
      <AlloyMarkFigure class="block size-full" />
    </span>
  )
}

function styleObject(
  style: JSX.HTMLAttributes<HTMLSpanElement>["style"],
): JSX.CSSProperties {
  return typeof style === "object" ? style : {}
}

function AlloyMarkFigure(props: { class?: string }) {
  return (
    <svg
      viewBox="-20.29 -18.29 292.57 292.57"
      aria-hidden="true"
      class={props.class}
      fill="none"
      stroke="currentColor"
      stroke-width={14}
      stroke-linejoin="round"
      stroke-linecap="round"
    >
      <path d="M32 160 L55 220 L157 172 L220 66 L163 36 L105 72 Z" />
      <path d="M32 160 L98 127 L157 172 M98 127 L163 36" />
    </svg>
  )
}

export { AlloyLogo }
