import { createSignal, onSettled, type Accessor } from "solid-js"

import { getThemeState, subscribeTheme, type ThemeState } from "@/ui/lib/theme"

/** The live theme, updating on changes from this tab, others, and the OS. */
export function useThemeState(): Accessor<ThemeState> {
  const [state, setState] = createSignal(getThemeState())
  onSettled(() => subscribeTheme(() => setState(getThemeState())))
  return state
}
