import type { JSX } from "@solidjs/web"
import { Show, type Accessor } from "solid-js"

import type { LoginSplashConfig } from "@/api/schema.gen"
import { useOpenSettings } from "@/lib/use-open-settings"

/**
 * SEAMS. The layouts in this directory are final; the feature components
 * they place are ported by later work. Each export below is the one place a
 * layout reaches a feature: replace a stand-in's body with the real
 * component (keep the export name and props), and the layouts pick it up.
 *
 * Stand-ins render nothing, or the least markup that keeps the app usable
 * for development. They are marked "stand-in" in the DOM.
 */

/**
 * Root overlays, mounted once beside every page:
 * `OAuthErrorToast` (components/auth/oauth-error-toast) and
 * `ReactivateAccountPrompt` (components/account/reactivate-account-prompt),
 * both lazy in the legacy root.
 */
export function RootOverlays() {
  return null
}

/**
 * Context providers around the `(app)` layout: `AppSearchProvider`
 * (components/search/app-search) and `UploadFlowProvider`
 * (components/upload/upload-flow-controls). Legacy wraps the shell in both
 * and the dialogs in the search provider only; wrapping everything in both
 * is fine.
 */
export function AppProviders(props: { children: JSX.Element }) {
  return props.children
}

/**
 * The shell's navigation: `HomeSidebar` and `HomeHeader`
 * (components/layout). `uploads` shows the header's upload button.
 */
export function AppChrome(props: { uploads: boolean }) {
  const openSettings = useOpenSettings()
  return (
    <header
      data-slot="app-header"
      data-stand-in="AppChrome"
      data-uploads={props.uploads ? "" : undefined}
      class="border-border flex h-[var(--header-h,3.5rem)] items-center gap-4 border-b px-4 text-sm"
    >
      <a href="/" class="font-semibold">
        alloy
      </a>
      <nav class="text-foreground-muted [&_a[aria-current=page]]:text-foreground flex gap-3">
        <a href="/">Home</a>
        <a href="/games">Games</a>
        <a href="/library">Library</a>
        <button type="button" onClick={openSettings}>
          Settings
        </button>
        <a href="/login">Login</a>
      </nav>
    </header>
  )
}

/**
 * The shell's floating parts after the page: `UploadFlow`
 * (components/upload/upload-flow) and `MobileBottomNav`
 * (components/layout/mobile-bottom-nav, which takes `session`).
 */
export function AppShellExtras(_props: { session: boolean }) {
  return null
}

/**
 * Whether the upload editor covers the page: legacy
 * `useWebUploadActionContext().selected !== null`
 * (components/upload/upload-flow-context). Called inside `AppProviders`.
 */
export function useUploadEditorOpen(): Accessor<boolean> {
  return () => false
}

/**
 * Hosts the page under the upload editor. Legacy renders
 * `<LibraryEditorPage uploadAction={...} />` (lazy) before the page while an
 * upload is selected, keeps the page mounted but hidden under it (so it
 * keeps its scroll position and state), and fades the page back in when the
 * editor closes (`animateWithMotionTokens` on the shell's main region).
 */
export function UploadEditorHost(props: { children: JSX.Element }) {
  return props.children
}

/** A clip the viewer moves to (prev/next), as the viewer reports it. */
export interface ClipViewerEntry {
  id: string
  gameId: string | null
}

/**
 * The clip viewer over any `(app)` page, opened by `?clip=<id>`:
 * `ClipViewerDialog` (components/clip/clip-viewer-dialog).
 */
export function ClipViewerSlot(props: {
  clipId: string | null
  onClose: () => void
  onNavigate: (entry: ClipViewerEntry) => void
}) {
  return (
    <Show when={props.clipId}>
      {(clipId) => (
        <StandInDialog name="ClipViewerDialog" onClose={props.onClose}>
          clip {clipId()}
        </StandInDialog>
      )}
    </Show>
  )
}

/**
 * The settings dialog: `SettingsDialog`
 * (components/routes/settings/settings-dialog). `section` is the open page
 * (`SETTINGS_OVERVIEW` for the menu) or null when closed.
 */
export function SettingsDialogSlot(props: {
  section: string | null
  onNavigate: (page: string) => void
  onOpenSection: (page: string) => void
  onBack: () => void
  onClose: () => void
}) {
  return (
    <Show when={props.section}>
      {(section) => (
        <StandInDialog name="SettingsDialog" onClose={props.onClose}>
          <p>section: {section()}</p>
          <div class="mt-2 flex gap-2 underline">
            <button type="button" onClick={() => props.onNavigate("profile")}>
              profile (replace)
            </button>
            <button
              type="button"
              onClick={() => props.onOpenSection("appearance")}
            >
              appearance (push)
            </button>
            <button type="button" onClick={() => props.onBack()}>
              back
            </button>
          </div>
        </StandInDialog>
      )}
    </Show>
  )
}

/**
 * The profile setup prompt after sign-up (`?welcome=true`):
 * `WelcomeProfileDialog` (components/auth/welcome-profile-dialog).
 */
export function WelcomeDialogSlot(props: {
  open: boolean
  onClose: () => void
}) {
  return (
    <Show when={props.open}>
      <StandInDialog name="WelcomeProfileDialog" onClose={props.onClose}>
        welcome
      </StandInDialog>
    </Show>
  )
}

/**
 * The frame of the sign-in pages, with the login splash behind them:
 * `AuthPageFrame` (components/auth/auth-page-frame).
 */
export function AuthFrame(props: {
  splash: LoginSplashConfig
  children: JSX.Element
}) {
  return (
    <div
      data-stand-in="AuthPageFrame"
      data-splash={props.splash.enabled ? "" : undefined}
      class="bg-background text-foreground flex min-h-screen w-full items-center justify-center p-6"
    >
      <div class="w-full max-w-md">{props.children}</div>
    </div>
  )
}

function StandInDialog(props: {
  name: string
  onClose: () => void
  children: JSX.Element
}) {
  return (
    <div
      role="dialog"
      data-stand-in={props.name}
      class="border-border bg-popover text-popover-foreground fixed right-4 bottom-4 z-50 rounded-lg border p-4 font-mono text-xs shadow-lg"
    >
      <p class="font-semibold">Stand-in: {props.name}</p>
      {props.children}
      <button
        type="button"
        class="mt-2 block underline"
        onClick={() => props.onClose()}
      >
        close
      </button>
    </div>
  )
}
