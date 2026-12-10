import type { JSX } from "@solidjs/web"
import type { Accessor } from "solid-js"
import { createContext, createEffect, createSignal, useContext } from "solid-js"

export interface SettingsSection {
  id: string
  label: string
  element: HTMLElement
}

interface SettingsSectionsStore {
  /** Registered subsections of the open panel, in document order. */
  sections: Accessor<SettingsSection[]>
  /** Adds a subsection; returns its unregister function. */
  register: (section: SettingsSection) => () => void
}

function createSettingsSectionsStore(): SettingsSectionsStore {
  const [sections, setSections] = createSignal<SettingsSection[]>([])
  return {
    sections,
    register: (section) => {
      // Lazy panels mount their subsections in render order, but a re-sort on
      // every registration keeps the list correct however they arrive.
      setSections((list) =>
        sortByDocumentOrder([
          ...list.filter((entry) => entry.id !== section.id),
          section,
        ]),
      )
      return () =>
        setSections((list) =>
          list.filter((entry) => entry.element !== section.element),
        )
    },
  }
}

// Stands in outside a provider, where nothing registers, so reads stay empty.
const EMPTY_SECTIONS: Accessor<SettingsSection[]> = () => []

const SettingsSectionsStoreContext =
  createContext<SettingsSectionsStore | null>(null)

/**
 * Collects the subsections the open panel renders so the sidebar can list them
 * as child entries. Panels register themselves on mount instead of the category
 * table declaring their sections, which would drift the moment a panel changes.
 */
export function SettingsSectionsProvider(props: { children?: JSX.Element }) {
  const store = createSettingsSectionsStore()
  return (
    <SettingsSectionsStoreContext value={store}>
      {props.children}
    </SettingsSectionsStoreContext>
  )
}

/** Subsections of the open panel, empty outside a provider. */
export function useSettingsSections(): Accessor<SettingsSection[]> {
  const store = useContext(SettingsSectionsStoreContext)
  return store?.sections ?? EMPTY_SECTIONS
}

/**
 * Registers a subsection; returns the ref callback to attach to its element.
 * The section registers once it is on screen and re-registers when `id` or
 * `label` change; a `null` label keeps it out of the list.
 *
 *   const ref = useRegisterSettingsSection(() => props.id, () => props.label)
 *   <section ref={ref}>…</section>
 */
export function useRegisterSettingsSection(
  id: Accessor<string>,
  label: Accessor<string | null>,
): (element: HTMLElement) => void {
  const store = useContext(SettingsSectionsStoreContext)
  const [element, setElement] = createSignal<HTMLElement | null>(null, {
    ownedWrite: true,
  })

  createEffect(
    () => ({ id: id(), label: label(), element: element() }),
    (next) => {
      if (!store || !next.label || !next.element) return
      return store.register({
        id: next.id,
        label: next.label,
        element: next.element,
      })
    },
  )

  return (node) => setElement(node)
}

function sortByDocumentOrder(sections: SettingsSection[]): SettingsSection[] {
  return [...sections].sort((a, b) =>
    a.element.compareDocumentPosition(b.element) &
    Node.DOCUMENT_POSITION_FOLLOWING
      ? -1
      : 1,
  )
}
