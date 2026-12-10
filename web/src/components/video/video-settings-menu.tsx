import { getClientLocale, localeToLanguageTag, t } from "@alloy/i18n"
import type { ComponentProps, JSX } from "@solidjs/web"
import { createSignal, For, omit, onSettled, Show } from "solid-js"

import {
  mobileDrawerContentClass,
  MobileDrawerHandle,
} from "@/components/app/mobile-drawer-surface"
import { Button } from "@/ui/components/button"
import {
  Drawer,
  DrawerClose,
  DrawerContent,
  DrawerTitle,
  DrawerTrigger,
} from "@/ui/components/drawer"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/ui/components/dropdown-menu"
import {
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  GaugeIcon,
  SettingsIcon,
  SlidersHorizontalIcon,
} from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import type { QualityOption } from "./video-player-types"

const PLAYBACK_RATES = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2] as const

type SettingsView = "main" | "quality" | "speed"

type SettingsChoice = {
  id: string
  label: string
  detail?: string
}

type SettingsSubmenu = {
  title: string
  choices: SettingsChoice[]
  selectedId: string | undefined
  onSelect: (id: string) => void
}

type SettingsRow = {
  view: "quality" | "speed"
  icon: () => JSX.Element
  label: string
  value: string
}

export type VideoSettingsMenuProps = {
  sheet: boolean
  sheetContainer: HTMLDivElement | null
  popoverContainer: HTMLDivElement | null | undefined
  triggerClassName: string
  glyphClassName: string
  qualityOptions: QualityOption[] | undefined
  selectedQualityId: string | undefined
  onSelectQuality: ((qualityId: string) => void) | undefined
  playbackRate: number
  onPlaybackRateChange: (rate: number) => void
  onOpenChange?: (open: boolean) => void
}

function playbackRateLabel(rate: number): string {
  if (rate === 1) return t("Normal")
  const value = new Intl.NumberFormat(localeToLanguageTag(getClientLocale()), {
    maximumFractionDigits: 2,
  }).format(rate)
  return `${value}×`
}

function useSettingsModel(props: VideoSettingsMenuProps) {
  const [view, setView] = createSignal<SettingsView>("main")
  const showQuality = () =>
    Boolean(
      props.qualityOptions &&
      props.qualityOptions.length > 1 &&
      props.onSelectQuality,
    )
  const selectedQuality = () =>
    props.qualityOptions?.find(
      (option) => option.id === props.selectedQualityId,
    )
  const speedChoices: SettingsChoice[] = PLAYBACK_RATES.map((rate) => ({
    id: String(rate),
    label: playbackRateLabel(rate),
  }))

  const sub = (): SettingsSubmenu | null => {
    const current = view()
    if (current === "quality" && showQuality()) {
      return {
        title: t("Quality"),
        choices: props.qualityOptions ?? [],
        selectedId: props.selectedQualityId,
        onSelect: (id) => props.onSelectQuality?.(id),
      }
    }
    if (current === "speed") {
      return {
        title: t("Playback speed"),
        choices: speedChoices,
        selectedId: String(props.playbackRate),
        onSelect: (id) => props.onPlaybackRateChange(Number(id)),
      }
    }
    return null
  }

  const rows = (): SettingsRow[] => {
    const speedRow: SettingsRow = {
      view: "speed",
      icon: () => <GaugeIcon />,
      label: t("Playback speed"),
      value: playbackRateLabel(props.playbackRate),
    }
    if (!showQuality()) return [speedRow]
    return [
      {
        view: "quality",
        icon: () => <SlidersHorizontalIcon />,
        label: t("Quality"),
        value: selectedQuality()?.label ?? "",
      },
      speedRow,
    ]
  }

  return { setView, sub, rows }
}

export function VideoSettingsMenu(props: VideoSettingsMenuProps) {
  const { setView, sub, rows } = useSettingsModel(props)
  const [open, setOpen] = createSignal(false)
  // Both primitives are controlled by `open`, so it can't drift from what is
  // on screen when `sheet` swaps the drawer for the dropdown mid-open.
  // Every opening starts on the overview; resetting on close would swap the
  // panel while its exit animation is still running.
  // Reported from the change itself, and once more when the menu unmounts
  // while open (e.g. the player drops its controls), so the chrome is never
  // left pinned.
  let reportedOpen = false
  const reportOpen = (next: boolean) => {
    if (reportedOpen === next) return
    reportedOpen = next
    props.onOpenChange?.(next)
  }
  const onOpenChange = (next: boolean) => {
    setOpen(next)
    if (next) setView("main")
    reportOpen(next)
  }
  onSettled(() => () => reportOpen(false))

  return (
    <Show
      when={props.sheet}
      fallback={
        <DropdownMenu open={open()} onOpenChange={onOpenChange}>
          <DropdownMenuTrigger
            render={(triggerProps) => (
              <SettingsButton
                {...triggerProps}
                class={props.triggerClassName}
                glyphClassName={props.glyphClassName}
              />
            )}
          />
          <DropdownMenuContent
            align="end"
            side="top"
            sideOffset={8}
            portalContainer={props.popoverContainer}
            // Size to the longest label (e.g. German "Wiedergabegeschwindigkeit")
            // instead of pushing the value and chevron out of a fixed width.
            class="w-max max-w-(--available-width) min-w-64 max-md:min-w-64"
          >
            <Show
              when={sub()}
              fallback={
                <For each={rows()}>
                  {(row) => (
                    <DropdownMenuItem
                      closeOnClick={false}
                      onClick={() => setView(row.view)}
                    >
                      {row.icon()}
                      <span class="text-foreground min-w-0 truncate">
                        {row.label}
                      </span>
                      <SettingsRowValue value={row.value} />
                      <ChevronRightIcon class="-mr-1" />
                    </DropdownMenuItem>
                  )}
                </For>
              }
            >
              {(current) => (
                <>
                  <DropdownMenuItem
                    closeOnClick={false}
                    aria-label={t("Back")}
                    class="text-foreground font-medium"
                    onClick={() => setView("main")}
                  >
                    <ChevronLeftIcon />
                    {current().title}
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuRadioGroup
                    value={current().selectedId}
                    onValueChange={(value) => current().onSelect(value)}
                  >
                    <For each={current().choices}>
                      {(choice) => (
                        <DropdownMenuRadioItem value={choice.id} closeOnClick>
                          {choice.label}
                          <Show when={choice.detail}>
                            <span class="text-foreground-dim ml-auto pl-3 text-xs">
                              {choice.detail}
                            </span>
                          </Show>
                        </DropdownMenuRadioItem>
                      )}
                    </For>
                  </DropdownMenuRadioGroup>
                </>
              )}
            </Show>
          </DropdownMenuContent>
        </DropdownMenu>
      }
    >
      <Drawer open={open()} onOpenChange={onOpenChange}>
        <DrawerTrigger
          render={(triggerProps) => (
            <SettingsButton
              {...triggerProps}
              class={props.triggerClassName}
              glyphClassName={props.glyphClassName}
            />
          )}
        />
        {/* Outside fullscreen the sheet goes on the body, as the legacy
            portal did, so a player inside the mobile viewer's forced dark
            subtree doesn't hand the sheet that theme. */}
        <DrawerContent
          container={props.sheetContainer ?? document.body}
          class={mobileDrawerContentClass}
        >
          <MobileDrawerHandle />
          <Show
            when={sub()}
            fallback={
              <DrawerTitle class="px-4 pt-3 pb-2 text-base">
                {t("Settings")}
              </DrawerTitle>
            }
          >
            {(current) => (
              <div class="flex items-center gap-1 px-2 pt-1 pb-1">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  aria-label={t("Back")}
                  class="size-11"
                  onClick={() => setView("main")}
                >
                  <ChevronLeftIcon />
                </Button>
                <DrawerTitle class="text-base">{current().title}</DrawerTitle>
              </div>
            )}
          </Show>
          <div class="min-h-0 overflow-y-auto px-2 pb-[max(1rem,env(safe-area-inset-bottom))]">
            <Show
              when={sub()}
              fallback={
                <For each={rows()}>
                  {(row) => (
                    <button
                      type="button"
                      class={cn(
                        sheetRowClass,
                        "[&>svg]:text-foreground-dim gap-3 [&>svg]:size-[18px] [&>svg]:shrink-0",
                      )}
                      onClick={() => setView(row.view)}
                    >
                      {row.icon()}
                      <span class="min-w-0 truncate">{row.label}</span>
                      <SettingsRowValue value={row.value} />
                      <ChevronRightIcon />
                    </button>
                  )}
                </For>
              }
            >
              {(current) => (
                <div role="radiogroup" aria-label={current().title}>
                  <For each={current().choices}>
                    {(choice) => (
                      <DrawerClose
                        role="radio"
                        aria-checked={
                          choice.id === current().selectedId ? "true" : "false"
                        }
                        class={sheetRowClass}
                        onClick={() => current().onSelect(choice.id)}
                      >
                        <span>{choice.label}</span>
                        <Show when={choice.detail}>
                          <span class="text-foreground-dim ml-auto pl-3 text-xs">
                            {choice.detail}
                          </span>
                        </Show>
                        <Show when={choice.id === current().selectedId}>
                          <CheckIcon
                            class={cn(
                              "text-accent size-4 shrink-0",
                              choice.detail ? "ml-3" : "ml-auto",
                            )}
                          />
                        </Show>
                      </DrawerClose>
                    )}
                  </For>
                </div>
              )}
            </Show>
          </div>
        </DrawerContent>
      </Drawer>
    </Show>
  )
}

const sheetRowClass =
  "hover:bg-surface-raised focus-visible:ring-ring flex min-h-12 w-full items-center rounded-lg px-3 text-left text-sm outline-none focus-visible:ring-2"

function SettingsRowValue(props: { value: JSX.Element }) {
  return (
    <span class="text-foreground-dim ml-auto shrink-0 pl-3 text-xs whitespace-nowrap">
      {props.value}
    </span>
  )
}

function SettingsButton(
  props: { glyphClassName: string } & Omit<
    ComponentProps<typeof Button>,
    "size"
  >,
) {
  const rest = omit(props, "class", "glyphClassName")
  return (
    <Button
      {...rest}
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label={t("Settings")}
      class={props.class}
    >
      <SettingsIcon class={props.glyphClassName} />
    </Button>
  )
}
