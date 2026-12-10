import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import type { Accessor } from "solid-js"
import {
  createContext,
  createMemo,
  createSignal,
  createUniqueId,
  flush,
  onSettled,
  useContext,
} from "solid-js"

import { errorMessage } from "@/lib/error-message"

/**
 * What a settings card reports to the save bar. Accessors, so the bar
 * follows the card's form without the card pushing snapshots.
 */
export interface SettingsFormSnapshot {
  /** The form has edits that differ from the saved values. */
  dirty: Accessor<boolean>
  /** A save is in flight. Defaults to `form.isSubmitting()` when the form has it. */
  saving?: Accessor<boolean>
  /** Invalid forms keep the shared save action disabled. Defaults to valid. */
  valid?: Accessor<boolean>
}

/**
 * The form a settings card registers; only its actions are used. A
 * `createForm` form from `@/lib/form` fits as is. Anything else can pass
 * `{ handleSubmit: save, reset: discard }`.
 *
 * `handleSubmit` reports a failed save either by rejecting or, like
 * `createForm`, by resolving `false` with the cause in `submitError()`.
 * Resolving `false` without a submit error (a validation failure) is not
 * reported as a save error: the form shows its own field errors.
 */
export interface SettingsSaveForm {
  handleSubmit: () => Promise<unknown>
  reset: () => void
  submitError?: () => unknown
  isSubmitting?: () => boolean
}

export type SettingsSaveFeedback =
  | { state: "idle" | "pending" | "success" }
  | { state: "error"; message: string }

/**
 * The shared save state of one settings dialog. Every reactive member is an
 * accessor; the rest are actions, so picking a member out of it is never a
 * reactive read.
 */
export interface SettingsSaveState {
  /** Any registered form has unsaved edits. */
  dirty: Accessor<boolean>
  /** Any registered form is saving. */
  saving: Accessor<boolean>
  /** Every dirty registered form can currently be saved. */
  valid: Accessor<boolean>
  /** Number of registered forms. */
  formCount: Accessor<number>
  /**
   * Bumped each time a close or tab switch is blocked by unsaved edits, so
   * the save banner can replay its attention flash per attempt.
   */
  attention: Accessor<number>
  /**
   * Outcome of the latest save, shown by the save banner. It lives here
   * rather than in the bar so every way of saving (the bar's button, Enter in
   * a form) reports through the same bar.
   */
  feedback: Accessor<SettingsSaveFeedback>
  requestAttention: () => void
  /** Saves every dirty form; never rejects, failures land in `feedback`. */
  saveAll: () => Promise<void>
  discardAll: () => void
}

interface RegisteredForm {
  id: string
  dirty: Accessor<boolean>
  saving: Accessor<boolean>
  valid: Accessor<boolean>
  save: () => Promise<void>
  discard: () => void
}

interface SettingsSaveStore extends SettingsSaveState {
  register: (form: RegisteredForm) => void
  unregister: (id: string) => void
  /** Cancels the pending feedback reset when the provider unmounts. */
  dispose: () => void
}

function createSettingsSaveStore(): SettingsSaveStore {
  // The list holds the cards' accessors, so the aggregate memos below track
  // each card's form directly; a registration only changes membership.
  const [forms, setForms] = createSignal<readonly RegisteredForm[]>([])
  const [attention, setAttention] = createSignal(0)
  const [feedback, setFeedback] = createSignal<SettingsSaveFeedback>({
    state: "idle",
  })
  let resetTimer: number | null = null
  const clearResetTimer = () => {
    if (resetTimer !== null) window.clearTimeout(resetTimer)
    resetTimer = null
  }

  const dirty = createMemo(() => forms().some((form) => form.dirty()))
  const saving = createMemo(() => forms().some((form) => form.saving()))
  const valid = createMemo(() =>
    forms().every((form) => !form.dirty() || form.valid()),
  )
  const formCount = createMemo(() => forms().length)

  return {
    dirty,
    saving,
    valid,
    formCount,
    attention,
    feedback,
    register: (form) =>
      setForms((list) => [
        ...list.filter((entry) => entry.id !== form.id),
        form,
      ]),
    unregister: (id) =>
      setForms((list) => list.filter((entry) => entry.id !== id)),
    requestAttention: () => setAttention((count) => count + 1),
    saveAll: async () => {
      if (saving() || !valid() || feedback().state === "pending") return
      clearResetTimer()
      setFeedback({ state: "pending" })
      try {
        const jobs: Promise<void>[] = []
        for (const form of forms()) {
          if (!form.dirty() || form.saving()) continue
          jobs.push(form.save())
        }
        await Promise.all(jobs)
        setFeedback({ state: "success" })
        resetTimer = window.setTimeout(() => {
          setFeedback({ state: "idle" })
          resetTimer = null
        }, 1400)
      } catch (cause) {
        setFeedback({
          state: "error",
          message: errorMessage(cause, t("Couldn't save changes")),
        })
      }
    },
    discardAll: () => {
      clearResetTimer()
      setFeedback({ state: "idle" })
      for (const form of forms()) {
        if (form.dirty()) form.discard()
      }
    },
    dispose: clearResetTimer,
  }
}

/** Any registered form has unsaved edits. */
export function selectSettingsDirty(state: SettingsSaveState): boolean {
  return state.dirty()
}

/** Any registered form is saving. */
export function selectSettingsSaving(state: SettingsSaveState): boolean {
  return state.saving()
}

/** Every dirty registered form can currently be saved. */
export function selectSettingsValid(state: SettingsSaveState): boolean {
  return state.valid()
}

const SettingsSaveStoreContext = createContext<SettingsSaveStore>()

/**
 * Collects the dirty/save/discard state of every settings form so the dialog
 * can turn the section header into one save banner and block closing with
 * unsaved edits.
 * Lives outside the dialog content, so it survives open/close transitions.
 * Scoped per provider: the settings dialog and page can be mounted together.
 */
export function SettingsSaveProvider(props: { children?: JSX.Element }) {
  const store = createSettingsSaveStore()
  onSettled(() => store.dispose)

  return (
    <SettingsSaveStoreContext value={store}>
      {props.children}
    </SettingsSaveStoreContext>
  )
}

/**
 * The settings save state of the enclosing dialog. Without an argument it
 * returns the whole state; with a selector it returns what the selector
 * picks, which is an accessor or an action (members are never plain values):
 *
 *   const saveAll = useSettingsSave((state) => state.saveAll)
 *   const dirty = useSettingsSave((state) => state.dirty) // dirty()
 *
 * Throws outside a {@link SettingsSaveProvider}.
 */
export function useSettingsSave(): SettingsSaveState
export function useSettingsSave<T>(selector: (state: SettingsSaveState) => T): T
export function useSettingsSave<T>(
  selector?: (state: SettingsSaveState) => T,
): SettingsSaveState | T {
  const store = useContext(SettingsSaveStoreContext)
  return selector ? selector(store) : store
}

/**
 * Registers a form with the settings save banner, which renders its
 * Cancel/Save controls. Forms keep no save footer of their own, so one
 * rendered outside a SettingsSaveProvider (the settings dialog and page)
 * throws instead of silently losing its only way to save. Saving submits the
 * form and Cancel resets it.
 *
 *   const form = createForm({ ... })
 *   useSettingsSaveBar(form, {
 *     dirty: () => form.isDirty(),
 *     valid: () => form.canSubmit(),
 *   })
 *
 * The form registers once the card has settled and unregisters when it
 * unmounts.
 */
export function useSettingsSaveBar(
  form: SettingsSaveForm,
  snapshot: SettingsFormSnapshot,
): void {
  const store = useContext(SettingsSaveStoreContext)
  const id = createUniqueId()
  const saving = snapshot.saving ?? (() => form.isSubmitting?.() ?? false)
  const valid = snapshot.valid ?? (() => true)

  onSettled(() => {
    store.register({
      id,
      dirty: snapshot.dirty,
      saving,
      valid,
      save: async () => {
        const result = await form.handleSubmit()
        if (result !== false) return
        // The form records its submit error in a store; apply it before reading.
        flush()
        const cause = form.submitError?.()
        if (cause !== null && cause !== undefined) throw cause
      },
      discard: () => form.reset(),
    })
    return () => store.unregister(id)
  })
}
