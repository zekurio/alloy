import { t } from "@alloy/i18n"
import type { ComponentProps, JSX } from "@solidjs/web"

import {
  DropdownMenuContent,
  DropdownMenuItem,
} from "@/ui/components/dropdown-menu"
import { ImageIcon, Trash2Icon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

export type MediaKind = "avatar" | "banner"

export function MediaEditOverlay(props: {
  tone?: "shade" | "control"
  children?: JSX.Element
}) {
  const tone = () => props.tone ?? "shade"
  return (
    <div
      class={cn(
        // Inherit the container's radius so the mask always matches the
        // avatar/banner shape — no per-call radius to keep in sync.
        "absolute inset-0 flex items-center justify-center rounded-[inherit] opacity-0 transition-opacity group-hover:opacity-100",
        tone() === "shade"
          ? "bg-[oklch(12%_0.01_250)]/50"
          : "bg-[oklch(12%_0.01_250)]/50 ring-1 ring-white/20 ring-inset",
      )}
    >
      <span
        class={cn(
          "inline-flex size-8 items-center justify-center rounded-full",
          tone() === "shade"
            ? "bg-transparent"
            : "bg-[oklch(12%_0.01_250)] shadow-[0_2px_10px_oklch(0_0_0_/_0.24)]",
        )}
      >
        {props.children}
      </span>
    </div>
  )
}

function MediaMenuItems(props: {
  kind: MediaKind
  onUpload: () => void
  onRemove: () => void
}) {
  return (
    <>
      <DropdownMenuItem onSelect={() => props.onUpload()}>
        <ImageIcon />
        <span>
          {props.kind === "avatar"
            ? t("Upload new avatar")
            : t("Upload new banner")}
        </span>
      </DropdownMenuItem>
      <DropdownMenuItem variant="destructive" onSelect={() => props.onRemove()}>
        <Trash2Icon />
        <span>
          {props.kind === "avatar" ? t("Remove avatar") : t("Remove banner")}
        </span>
      </DropdownMenuItem>
    </>
  )
}

export function MediaDropdownContent(props: {
  anchor: ComponentProps<typeof DropdownMenuContent>["anchor"] | null
  kind: MediaKind
  onUpload: () => void
  onRemove: () => void
}) {
  return (
    <DropdownMenuContent
      anchor={props.anchor ?? undefined}
      class="text-foreground w-max min-w-44"
    >
      <MediaMenuItems
        kind={props.kind}
        onUpload={props.onUpload}
        onRemove={props.onRemove}
      />
    </DropdownMenuContent>
  )
}
