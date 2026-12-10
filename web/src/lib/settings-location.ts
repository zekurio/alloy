import {
  browserHistory,
  type Location,
  type LocationChange,
  type NavigateOptions,
  type RouterHistory,
} from "@solidjs/router"

/**
 * Page for "settings, no page in particular", at `/settings`. A phone shows
 * the menu of pages for it; wider layouts fall through to the first page.
 */
export const SETTINGS_OVERVIEW = "overview"

/**
 * A settings page id: `SETTINGS_OVERVIEW` or a category id from the settings
 * screens (`components/routes/settings/settings-search`).
 */
export type SettingsPage = string

/** What a history entry carries while settings is open over its page. */
export interface SettingsHistoryState {
  /** The settings page open over this entry's page (see `_app.tsx`). */
  settingsPage?: string
  /** The entry below this one is the settings overview that opened it. */
  settingsFromOverview?: boolean
  /** The address the address bar shows for this entry. */
  settingsMask?: string
  /** Written by `settingsHistory`: the page's own URL under the mask. */
  settingsUnder?: string
}

/** The address of a settings page. A page id is its path under /settings/. */
export function settingsAddress(page: string): string {
  return page === SETTINGS_OVERVIEW
    ? "/settings"
    : `/settings/${page.split("/").map(encodeURIComponent).join("/")}`
}

/** The page a settings address names (`rest` is the `/settings/*rest` param). */
export function settingsPageFromSplat(splat: string | undefined): string {
  return splat?.replace(/\/+$/, "") || SETTINGS_OVERVIEW
}

/**
 * Opens a settings page over the current page. The real location stays on
 * that page, path, search and hash, and carries the settings page in its
 * history state, while the address bar shows the page's settings address.
 * Dropping the state and the mask is all it takes to close it again.
 *
 *   navigate(...settingsOverPage(location, "profile"))
 */
export function settingsOverPage(
  location: Location,
  page: string,
  fromOverview = false,
): [href: string, options: Partial<NavigateOptions<SettingsHistoryState>>] {
  const state: SettingsHistoryState = {
    settingsPage: page,
    settingsMask: settingsAddress(page),
  }
  if (fromOverview) state.settingsFromOverview = true
  return [
    location.pathname + location.search + location.hash,
    { state, scroll: false, resolve: false },
  ]
}

/** The settings state of a router location, when it has any. */
export function settingsState(location: Location): SettingsHistoryState {
  const state = location.state
  if (typeof state !== "object" || state === null) return {}
  const result: SettingsHistoryState = {}
  if ("settingsPage" in state && typeof state.settingsPage === "string")
    result.settingsPage = state.settingsPage
  if ("settingsFromOverview" in state && state.settingsFromOverview === true)
    result.settingsFromOverview = true
  return result
}

function maskOf(state: unknown, key: "settingsMask" | "settingsUnder") {
  if (typeof state !== "object" || state === null || !(key in state))
    return null
  // SAFETY: `in` narrowed the key; the value is checked right below.
  const value = (state as SettingsHistoryState)[key]
  return typeof value === "string" ? value : null
}

/**
 * Browser history with address masking, the one thing the router does not
 * do itself (TanStack Router's `mask`). A navigation whose state carries
 * `settingsMask` writes that address to the address bar and keeps the real
 * URL in the entry's state as `settingsUnder`; reading an entry back (back,
 * forward, reload) answers the real URL. So the router keeps rendering the
 * page under the settings dialog while the address bar shows
 * `/settings/<page>`, and copying that address opens the settings route.
 */
export function settingsHistory(): RouterHistory {
  const base = browserHistory()
  return {
    ...base,
    get() {
      const source = base.get()
      if (typeof source === "string") return source
      const under = maskOf(source.state, "settingsUnder")
      return under ? { ...source, value: under } : source
    },
    set(next: LocationChange) {
      const mask = maskOf(next.state, "settingsMask")
      if (!mask) {
        base.set(next)
        return
      }
      base.set({
        ...next,
        value: mask,
        state: Object.assign({}, next.state, { settingsUnder: next.value }),
      })
    },
  }
}
