import type { Accessor } from "solid-js"
import { createEffect, createSignal, For, Show } from "solid-js"

import {
  type SettingsSection,
  useSettingsSections,
} from "@/components/routes/settings/settings-sections-context"

/**
 * Child entries for the active sidebar category: one per subsection of the open
 * panel, highlighting whichever is currently in view.
 */
export function SettingsSectionNav(props: {
  /** The panel's scrolling element. */
  scroller: HTMLDivElement | null
}) {
  const sections = useSettingsSections()
  const scroller = () => props.scroller
  const activeId = useSectionInView(scroller, sections)
  const worthNavigating = useOverflows(scroller, sections)

  // A single subsection is just the panel again, and on a panel that fits on
  // screen every entry scrolls to what you can already see.
  return (
    <Show when={sections().length >= 2 && worthNavigating()}>
      <div class="mt-1 ml-[1.375rem] flex flex-col">
        <For each={sections()}>
          {(section) => (
            <button
              type="button"
              onClick={() =>
                section.element.scrollIntoView({
                  behavior: "smooth",
                  block: "start",
                })
              }
              class={[
                "truncate border-l-2 py-2 pl-3 text-left text-sm transition-colors",
                section.id === activeId()
                  ? "border-accent text-foreground"
                  : "border-border text-foreground-dim hover:border-foreground-muted hover:text-foreground",
              ]}
            >
              {section.label}
            </button>
          )}
        </For>
      </div>
    </Show>
  )
}

/**
 * Whether the panel is tall enough that jumping between sections beats
 * scrolling. Sections re-register and resize as panel data loads, so both feed
 * the measurement.
 */
function useOverflows(
  scroller: Accessor<HTMLDivElement | null>,
  sections: Accessor<SettingsSection[]>,
): Accessor<boolean> {
  const [overflows, setOverflows] = createSignal(false)

  createEffect(
    () => ({ scroller: scroller(), sections: sections() }),
    (current) => {
      const element = current.scroller
      if (!element) {
        setOverflows(false)
        return
      }

      // A quarter of a viewport of overflow is about where scrolling starts to
      // cost more than a click.
      const update = () =>
        setOverflows(element.scrollHeight > element.clientHeight * 1.25)

      update()
      const observer = new ResizeObserver(update)
      observer.observe(element)
      for (const section of current.sections) observer.observe(section.element)
      return () => observer.disconnect()
    },
  )

  return overflows
}

function useSectionInView(
  scroller: Accessor<HTMLDivElement | null>,
  sections: Accessor<SettingsSection[]>,
): Accessor<string | null> {
  const [activeId, setActiveId] = createSignal<string | null>(null)

  createEffect(
    () => ({ scroller: scroller(), sections: sections() }),
    (current) => {
      const element = current.scroller
      const list = current.sections
      if (!element || list.length === 0) {
        setActiveId(null)
        return
      }

      let frame = 0
      const update = () => {
        frame = 0
        // The last heading to pass the top quarter of the viewport is the
        // section being read. The final section is often too short to ever
        // reach that line, so hitting the bottom of the scroller selects it
        // outright.
        const line =
          element.getBoundingClientRect().top + element.clientHeight / 4
        const atBottom =
          element.scrollTop + element.clientHeight >= element.scrollHeight - 2
        const found = atBottom
          ? list[list.length - 1]
          : list.reduce(
              (best, section) =>
                section.element.getBoundingClientRect().top <= line
                  ? section
                  : best,
              list[0],
            )
        setActiveId(found.id)
      }

      const schedule = () => {
        if (frame) return
        frame = requestAnimationFrame(update)
      }

      update()
      element.addEventListener("scroll", schedule, { passive: true })
      // Async content growing an earlier section shifts every later heading
      // without a scroll event, so resizes feed the same recompute.
      const observer = new ResizeObserver(schedule)
      observer.observe(element)
      for (const section of list) observer.observe(section.element)
      return () => {
        element.removeEventListener("scroll", schedule)
        observer.disconnect()
        if (frame) cancelAnimationFrame(frame)
      }
    },
  )

  return activeId
}
