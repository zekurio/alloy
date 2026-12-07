import type { ClipPrivacy, ClipRow } from "@alloy/api"
import { t, tp } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import { ConfirmDeleteDialog } from "@alloy/ui/components/confirm-delete-dialog"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@alloy/ui/components/dropdown-menu"
import { useWindowEvent } from "@alloy/ui/hooks/use-window-event"
import { toast } from "@alloy/ui/lib/toast"
import { cn } from "@alloy/ui/lib/utils"
import {
  ListChecksIcon,
  CheckIcon,
  ChevronDownIcon,
  EyeIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react"
import { useCallback, useMemo, useState } from "react"
import type { ReactNode } from "react"

import { PRIVACY_BY_VALUE } from "@/lib/clip-fields"
import {
  useDeleteClipMutation,
  useUpdateClipMutation,
} from "@/lib/clip-queries"

export interface LibrarySelection {
  /** Selected clips that the current filters still show. */
  ids: ReadonlySet<string>
  selecting: boolean
  /** Turns picking on without a pick yet, from the toolbar's Select. */
  setPicking: (on: boolean) => void
  toggle: (id: string) => void
  selectAll: () => void
  clear: () => void
}

/**
 * Which library clips are picked for a bulk action. Picks the filters hide
 * drop out, so an action only touches clips the grid shows.
 */
export function useLibrarySelection(rows: ClipRow[]): LibrarySelection {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  const [picking, setPicking] = useState(false)
  const ids = useMemo(() => {
    const next = new Set<string>()
    for (const row of rows) if (picked.has(row.id)) next.add(row.id)
    return next
  }, [rows, picked])

  const toggle = useCallback((id: string) => {
    setPicked((previous) => {
      const next = new Set(previous)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }, [])
  const selectAll = useCallback(() => {
    setPicked(new Set(rows.map((row) => row.id)))
  }, [rows])
  const clear = useCallback(() => {
    setPicked(new Set())
    setPicking(false)
  }, [])

  const onKeyDown = useCallback(
    (event: KeyboardEvent) => {
      if (event.key === "Escape" && (picking || ids.size > 0)) clear()
    },
    [picking, ids.size, clear],
  )
  useWindowEvent("keydown", onKeyDown)

  return {
    ids,
    selecting: picking || ids.size > 0,
    setPicking,
    toggle,
    selectAll,
    clear,
  }
}

/**
 * A library card with its pick box. Once anything is picked, the whole
 * thumbnail toggles the pick instead of opening the editor.
 */
export function SelectableClip({
  title,
  selected,
  selecting,
  onToggle,
  children,
}: {
  title: string
  selected: boolean
  selecting: boolean
  onToggle: () => void
  children: ReactNode
}) {
  return (
    <div
      className="group/select relative"
      data-selected={selected ? "" : undefined}
    >
      {children}
      {selecting ? (
        <button
          type="button"
          tabIndex={-1}
          aria-hidden
          onClick={onToggle}
          className="absolute inset-x-0 top-0 z-20 aspect-video cursor-default md:rounded-lg"
        />
      ) : null}
      <span
        aria-hidden
        className={cn(
          "pointer-events-none absolute inset-x-0 top-0 z-20 aspect-video md:rounded-lg",
          "transition-shadow duration-[var(--duration-fast)] ease-[var(--ease-out)]",
          selected
            ? "ring-accent ring-3 ring-inset"
            : selecting && "bg-black/25",
        )}
      />
      <button
        type="button"
        role="checkbox"
        aria-checked={selected}
        aria-label={t("Select {title}", { title })}
        onClick={onToggle}
        className={cn(
          "absolute top-2 right-2 z-30 grid size-7 place-items-center rounded-full border-2 backdrop-blur-sm",
          "transition-[opacity,background-color,border-color] duration-[var(--duration-fast)] ease-[var(--ease-out)]",
          "focus-visible:ring-ring focus-visible:opacity-100 focus-visible:ring-2 focus-visible:outline-none",
          selected
            ? "border-accent bg-accent text-accent-foreground"
            : "border-[1.5px] border-white/75 bg-black/65 text-transparent shadow-[0_0_0_1px_oklch(0_0_0/0.4)] hover:border-white",
          selecting || selected
            ? "opacity-100"
            : "opacity-0 group-hover/select:opacity-100",
        )}
      >
        <CheckIcon className="size-4" strokeWidth={3} />
      </button>
    </div>
  )
}

const PRIVACY_CHOICES = [
  PRIVACY_BY_VALUE.public,
  PRIVACY_BY_VALUE.unlisted,
  PRIVACY_BY_VALUE.private,
]

/** Bulk actions for the picked clips, floating over the bottom of the grid. */
export function LibrarySelectionBar({
  selection,
  total,
}: {
  selection: LibrarySelection
  total: number
}) {
  const update = useUpdateClipMutation()
  const remove = useDeleteClipMutation()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const count = selection.ids.size

  if (!selection.selecting) return null

  const setPrivacy = async (privacy: ClipPrivacy) => {
    setBusy(true)
    const ids = [...selection.ids]
    const results = await Promise.allSettled(
      ids.map((clipId) => update.mutateAsync({ clipId, input: { privacy } })),
    )
    setBusy(false)
    const failed = results.filter((r) => r.status === "rejected").length
    const label = PRIVACY_BY_VALUE[privacy].label
    if (failed > 0) {
      toast.error(
        tp(
          failed,
          "Couldn't update {count} clip",
          "Couldn't update {count} clips",
        ),
      )
      return
    }
    toast.success(
      tp(
        count,
        "{count} clip set to {visibility}",
        "{count} clips set to {visibility}",
        {
          visibility: label,
        },
      ),
    )
    selection.clear()
  }

  const deleteSelected = async () => {
    setBusy(true)
    const ids = [...selection.ids]
    const results = await Promise.allSettled(
      ids.map((clipId) => remove.mutateAsync({ clipId })),
    )
    setBusy(false)
    setConfirmOpen(false)
    const failed = results.filter((r) => r.status === "rejected").length
    if (failed > 0) {
      toast.error(
        tp(
          failed,
          "Couldn't delete {count} clip",
          "Couldn't delete {count} clips",
        ),
      )
      return
    }
    toast.success(tp(count, "{count} clip deleted", "{count} clips deleted"))
    selection.clear()
  }

  return (
    <>
      <div
        role="toolbar"
        aria-label={t("Selected clips")}
        className={cn(
          "absolute bottom-6 left-1/2 z-40 flex -translate-x-1/2 items-center gap-1 rounded-xl border p-1.5 pl-4",
          "border-white/15 bg-surface-raised/95 shadow-[0_0_0_1px_oklch(0_0_0/0.6),0_24px_56px_-8px_oklch(0_0_0/0.95)] backdrop-blur-md",
          "animate-in fade-in-0 slide-in-from-bottom-2 duration-[var(--duration-base)]",
          "max-md:bottom-[calc(var(--bottomnav-h)+env(safe-area-inset-bottom)+12px)]",
        )}
      >
        <span className="text-foreground pr-2 text-sm font-semibold whitespace-nowrap tabular-nums">
          {t("{count} selected", { count })}
        </span>
        {count < total ? (
          <Button variant="ghost" onClick={selection.selectAll}>
            <ListChecksIcon className="size-4" />
            {t("Select all")}
          </Button>
        ) : null}
        <span aria-hidden className="bg-border mx-1 h-5 w-px" />
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button variant="ghost" disabled={busy || count === 0}>
                <EyeIcon className="size-4" />
                {t("Visibility")}
                <ChevronDownIcon className="size-4" />
              </Button>
            }
          />
          <DropdownMenuContent side="top" align="center" sideOffset={8}>
            {PRIVACY_CHOICES.map((option) => {
              const Icon = option.icon
              return (
                <DropdownMenuItem
                  key={option.value}
                  onClick={() => void setPrivacy(option.value)}
                >
                  <Icon />
                  {option.label}
                </DropdownMenuItem>
              )
            })}
          </DropdownMenuContent>
        </DropdownMenu>
        <span aria-hidden className="bg-border mx-1 h-5 w-px" />
        <Button
          variant="ghost"
          className="hover:bg-danger-soft text-[color-mix(in_oklab,var(--danger)_75%,white)] hover:text-[color-mix(in_oklab,var(--danger)_75%,white)]"
          disabled={busy || count === 0}
          onClick={() => setConfirmOpen(true)}
        >
          <Trash2Icon className="size-4" />
          {t("Delete")}
        </Button>
        <span aria-hidden className="bg-border mx-1 h-5 w-px" />
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("Clear selection")}
          onClick={selection.clear}
        >
          <XIcon className="size-4" />
        </Button>
      </div>
      <ConfirmDeleteDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        title={tp(count, "Delete {count} clip?", "Delete {count} clips?")}
        description={t(
          "They will be removed from the server. This can't be undone.",
        )}
        confirmLabel={t("Delete clips")}
        pendingLabel={t("Deleting...")}
        pending={busy}
        onConfirm={() => void deleteSelected()}
      />
    </>
  )
}
