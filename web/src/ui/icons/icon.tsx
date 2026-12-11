import type { JSX } from "@solidjs/web"
import { omit } from "solid-js"

export interface IconProps extends JSX.SvgSVGAttributes<SVGSVGElement> {
  /** Width and height in pixels. Tailwind `size-*` classes override it. */
  size?: number | string
}

/**
 * The shared `<svg>` shell of every icon in `./index.tsx`. Icons are the
 * Lucide drawings (24px grid, 2px round strokes, `currentColor`), inlined so
 * the app ships only the ones it uses.
 */
export function Icon(props: IconProps) {
  const rest = omit(props, "size", "children")
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={props.size ?? 24}
      height={props.size ?? 24}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      {...rest}
    >
      {props.children}
    </svg>
  )
}
