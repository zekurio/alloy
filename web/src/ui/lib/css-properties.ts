import type { JSX } from "@solidjs/web"

type CSSVariableProperties = JSX.CSSProperties & {
  [property: `--${string}`]: string | number | undefined
}

/** Types an inline style that sets custom properties next to regular ones. */
export function cssVariables(
  properties: CSSVariableProperties,
): JSX.CSSProperties {
  return properties
}
