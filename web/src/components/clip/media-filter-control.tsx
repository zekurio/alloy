import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { For, Show } from "solid-js"

import type { MediaFilter } from "@/lib/contracts"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/ui/components/dropdown-menu"
import { CheckIcon, ClapperboardIcon, ImageIcon, LayersIcon } from "@/ui/icons"

import { ToolbarChipTrigger } from "./toolbar-controls"

const OPTIONS: ReadonlyArray<{
  key: MediaFilter
  label: () => string
  icon: () => JSX.Element
}> = [
  { key: "all", label: () => t("All media"), icon: () => <LayersIcon /> },
  { key: "video", label: () => t("Clips"), icon: () => <ClapperboardIcon /> },
  { key: "image", label: () => t("Screenshots"), icon: () => <ImageIcon /> },
]

/**
 * Narrows a page to clips, screenshots, or both. A chip like the visibility
 * and sort menus beside it, with the sidebar's icons for each kind, so the
 * toolbar reads as one set of controls.
 */
export function MediaFilterControl(props: {
  value: MediaFilter
  onChange: (value: MediaFilter) => void
}) {
  const current = () =>
    OPTIONS.find((option) => option.key === props.value) ?? OPTIONS[0]
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={(triggerProps) => (
          <ToolbarChipTrigger
            {...triggerProps}
            icon={current()?.icon()}
            label={current()?.label()}
            aria-label={t("Media type")}
            data-active={props.value !== "all" ? "" : undefined}
          />
        )}
      />
      <DropdownMenuContent
        align="end"
        sideOffset={6}
        class="w-max! min-w-48! md:min-w-40!"
      >
        <For each={OPTIONS}>
          {(option) => (
            <DropdownMenuItem
              class="w-full pr-8 text-left whitespace-nowrap"
              onSelect={() => props.onChange(option.key)}
            >
              {option.icon()}
              {option.label()}
              <Show when={option.key === props.value}>
                <CheckIcon class="absolute right-2.5" />
              </Show>
            </DropdownMenuItem>
          )}
        </For>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
