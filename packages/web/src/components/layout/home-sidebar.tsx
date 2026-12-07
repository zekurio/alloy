import { t } from "@alloy/i18n"
import {
  AppSidebar,
  AppSidebarItem,
  AppSidebarItemIcon,
  AppSidebarItemLabel,
  AppSidebarNav,
} from "@alloy/ui/components/app-sidebar"
import { Link } from "@tanstack/react-router"
import {
  GamepadIcon,
  ClapperboardIcon,
  LibraryIcon,
  ImageIcon,
} from "lucide-react"
import { Suspense } from "react"
import type { ComponentProps, ReactNode } from "react"

import { useNavFlags } from "./use-nav-flags"

/**
 * Permanent navigation rail: each destination shows its glyph over a short
 * label, so the rail reads without hovering. The user menu lives in the
 * header, so the rail only carries navigation.
 */
export function HomeSidebar() {
  return (
    <AppSidebar className="hidden md:flex">
      <AppSidebarNav aria-label={t("Primary")}>
        <Suspense fallback={<SidebarNavFallback />}>
          <SidebarNav />
        </Suspense>
      </AppSidebarNav>
    </AppSidebar>
  )
}

function SidebarNav() {
  const flags = useNavFlags()

  return (
    <>
      <SidebarNavItem
        active={flags.isHome}
        label={t("Clips")}
        render={<Link to="/" />}
      >
        <ClapperboardIcon />
      </SidebarNavItem>
      <SidebarNavItem
        active={flags.isScreenshots}
        label={t("Screenshots")}
        render={<Link to="/screenshots" />}
      >
        <ImageIcon />
      </SidebarNavItem>
      <SidebarNavItem
        active={flags.isGames}
        label={t("Games")}
        render={<Link to="/games" />}
      >
        <GamepadIcon />
      </SidebarNavItem>
      <SidebarNavItem
        active={flags.isLibrary}
        label={t("Library")}
        render={<Link to="/library" />}
      >
        <LibraryIcon />
      </SidebarNavItem>
    </>
  )
}

function SidebarNavFallback() {
  return (
    <>
      <SidebarNavItem label={t("Clips")}>
        <ClapperboardIcon />
      </SidebarNavItem>
      <SidebarNavItem label={t("Screenshots")}>
        <ImageIcon />
      </SidebarNavItem>
      <SidebarNavItem label={t("Games")}>
        <GamepadIcon />
      </SidebarNavItem>
      <SidebarNavItem label={t("Library")}>
        <LibraryIcon />
      </SidebarNavItem>
    </>
  )
}

function SidebarNavItem({
  active,
  label,
  render,
  children,
}: {
  active?: boolean
  label: string
  render?: ComponentProps<typeof AppSidebarItem>["render"]
  children: ReactNode
}) {
  return (
    <AppSidebarItem active={active} render={render}>
      <AppSidebarItemIcon>{children}</AppSidebarItemIcon>
      <AppSidebarItemLabel>{label}</AppSidebarItemLabel>
    </AppSidebarItem>
  )
}
