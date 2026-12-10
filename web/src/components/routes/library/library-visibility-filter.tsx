import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { For, Show } from "solid-js"

import { ToolbarChipTrigger } from "@/components/clip/toolbar-controls"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/ui/components/dropdown-menu"
import { CheckIcon, EyeIcon, GlobeIcon, Link2Icon, LockIcon } from "@/ui/icons"

import type { LibraryVisibility } from "./library-entries"

const OPTIONS: ReadonlyArray<{
  key: LibraryVisibility
  label: string
  icon: () => JSX.Element
}> = [
  { key: "any", label: t("Any visibility"), icon: () => <EyeIcon /> },
  { key: "public", label: t("Public"), icon: () => <GlobeIcon /> },
  { key: "unlisted", label: t("Unlisted"), icon: () => <Link2Icon /> },
  { key: "private", label: t("Private"), icon: () => <LockIcon /> },
]

/**
 * Narrows the library to uploads with one visibility, with the same icons as
 * the thumbnail tags, so finding what's still unlisted or private takes one
 * pick.
 */
export function LibraryVisibilityFilter(props: {
  value: LibraryVisibility
  onChange: (value: LibraryVisibility) => void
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
            label={current()?.label}
            aria-label={t("Visibility")}
            data-active={props.value !== "any" ? "" : undefined}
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
              {option.label}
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
