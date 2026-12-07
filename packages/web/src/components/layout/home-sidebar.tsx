import { t } from "@alloy/i18n"
import {
  AppSidebar,
  AppSidebarGroup,
  AppSidebarItem,
  AppSidebarItemIcon,
  AppSidebarItemLabel,
  AppSidebarNav,
  AppSidebarSeparator,
} from "@alloy/ui/components/app-sidebar"
import { Link, useRouterState } from "@tanstack/react-router"
import {
  ClapperboardIcon,
  GamepadIcon,
  ImageIcon,
  LayersIcon,
  UserRoundIcon,
} from "lucide-react"
import { Suspense } from "react"
import type { ComponentProps, ReactNode } from "react"

import { useSuspenseSession } from "@/lib/session-suspense"

import { useNavFlags } from "./use-nav-flags"
import { SidebarUserMenu } from "./user-menu"

/**
 * Permanent navigation: what everyone on the server shares, then what is the
 * viewer's own, with the account menu pinned to the bottom. Each row pairs a glyph
 * with its label and highlights as a whole for the current page.
 */
export function HomeSidebar() {
  return (
    <AppSidebar className="hidden md:flex">
      <AppSidebarNav aria-label={t("Primary")}>
        <Suspense fallback={<BrowseItems />}>
          <BrowseNav />
        </Suspense>
      </AppSidebarNav>
      <Suspense fallback={null}>
        <PersonalNav />
      </Suspense>
      <AppSidebarGroup className="mt-auto">
        <SidebarUserMenu />
      </AppSidebarGroup>
    </AppSidebar>
  )
}

function BrowseNav() {
  const flags = useNavFlags()
  return <BrowseItems flags={flags} />
}

function BrowseItems({ flags }: { flags?: ReturnType<typeof useNavFlags> }) {
  return (
    <>
      <SidebarNavItem
        active={flags?.isHome}
        label={t("Clips")}
        render={<Link to="/" />}
      >
        <ClapperboardIcon />
      </SidebarNavItem>
      <SidebarNavItem
        active={flags?.isScreenshots}
        label={t("Screenshots")}
        render={<Link to="/screenshots" />}
      >
        <ImageIcon />
      </SidebarNavItem>
      <SidebarNavItem
        active={flags?.isGames}
        label={t("Games")}
        render={<Link to="/games" />}
      >
        <GamepadIcon />
      </SidebarNavItem>
    </>
  )
}

function PersonalNav() {
  const session = useSuspenseSession()
  const flags = useNavFlags()
  const handle = session?.user.username ?? null
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const onOwnProfile =
    handle !== null &&
    (pathname === `/u/${handle}` || pathname.startsWith(`/u/${handle}/`))

  if (!session) return null

  return (
    <>
      <AppSidebarSeparator />
      <AppSidebarNav aria-label={t("Your content")}>
        <SidebarNavItem
          active={flags.isLibrary}
          label={t("Library")}
          render={<Link to="/library" />}
        >
          <LayersIcon />
        </SidebarNavItem>
        {handle ? (
          <SidebarNavItem
            active={onOwnProfile}
            label={t("Your profile")}
            render={<Link to="/u/$username" params={{ username: handle }} />}
          >
            <UserRoundIcon />
          </SidebarNavItem>
        ) : null}
      </AppSidebarNav>
    </>
  )
}

function SidebarNavItem({
  active,
  label,
  render,
  onClick,
  children,
}: {
  active?: boolean
  label: string
  render?: ComponentProps<typeof AppSidebarItem>["render"]
  onClick?: () => void
  children: ReactNode
}) {
  return (
    <AppSidebarItem active={active} render={render} onClick={onClick}>
      <AppSidebarItemIcon>{children}</AppSidebarItemIcon>
      <AppSidebarItemLabel>{label}</AppSidebarItemLabel>
    </AppSidebarItem>
  )
}
