import { createMemo, createStore, flush, snapshot } from "solid-js"

/**
 * A small form state helper: field values, touched/dirty state, sync and
 * async validators, submit state and the submit error. It covers what the
 * legacy screens used from TanStack Form.
 *
 *   const form = createForm({
 *     defaultValues: { username: "" },
 *     validators: { username: { onChange: validateUsername } },
 *     onSubmit: async (values) => {
 *       await api.updateMe({ body: values })
 *     },
 *   })
 *
 *   <form onSubmit={form.handleSubmit}>
 *     <input
 *       value={form.values.username}
 *       onInput={(e) => form.setValue("username", e.currentTarget.value)}
 *       onBlur={() => form.blur("username")}
 *       aria-invalid={form.shownError("username") ? true : undefined}
 *     />
 *     <FieldError errors={form.shownErrors("username")} />
 *     <Button type="submit" disabled={!form.canSubmit()}>Save</Button>
 *   </form>
 *
 * The values live in a store, which is also the inputs' draft (Solid's
 * "Form inputs" rule): `value={form.values.x}` plus `onInput` writing back.
 * Errors show once a field was changed or left, or a submit was tried, so a
 * fresh form doesn't open full of complaints.
 */

/** Returns an error message, or undefined when the value is fine. */
export type Validator<Value> = (value: Value) => string | undefined

export interface FieldValidators<Value> {
  /** Runs on every change (and on submit). */
  onChange?: Validator<Value>
  /** Runs when the field is left (and on submit). */
  onBlur?: Validator<Value>
  /** Runs only on submit; its error clears on the next change. */
  onSubmit?: Validator<Value>
  /** Runs after `onChange` passes, debounced; submit waits for it. */
  onChangeAsync?: (value: Value) => Promise<string | undefined>
  /** Debounce for `onChangeAsync`, default 300 ms. */
  onChangeAsyncDebounceMs?: number
}

/** The names of a form's fields. */
export type FieldName<Values> = keyof Values & string

export interface FormOptions<Values> {
  defaultValues: Values
  validators?: { [Name in FieldName<Values>]?: FieldValidators<Values[Name]> }
  /**
   * Called with the values once every validator passes. A throw lands in
   * `submitError()`; the form stays as it was.
   */
  onSubmit: (values: Values, form: Form<Values>) => void | Promise<void>
}

interface FieldErrors {
  change?: string
  blur?: string
  submit?: string
  async?: string
}

type ErrorSource = keyof FieldErrors

const ERROR_ORDER: readonly ErrorSource[] = [
  "change",
  "blur",
  "submit",
  "async",
]

interface FieldMeta {
  touched: boolean
  errors: FieldErrors
}

interface FormState<Values> {
  values: Values
  defaults: Values
  meta: { [Name in FieldName<Values>]?: FieldMeta }
  submitting: boolean
  validating: number
  attempts: number
  submitError: unknown
}

export interface ResetOptions {
  /** Keep the current defaults (dirty state compares with them). */
  keepDefaultValues?: boolean
}

export interface Form<Values> {
  /** The current values (a read-only store; read properties to track). */
  readonly values: Values
  setValue<Name extends FieldName<Values>>(
    name: Name,
    value: Values[Name],
  ): void
  /** Marks the field left: touched, and runs its `onBlur` validator. */
  blur(name: FieldName<Values>): void
  /** The field's current errors, in validator order. */
  errors(name: FieldName<Values>): string[]
  /** `errors(name)`, once the field was touched or a submit was tried. */
  shownErrors(name: FieldName<Values>): string[] | undefined
  /** The first shown error. */
  shownError(name: FieldName<Values>): string | undefined
  touched(name: FieldName<Values>): boolean
  /** Whether the field's value differs from its default. */
  dirty(name: FieldName<Values>): boolean
  /** Whether any value differs from its default. */
  isDirty(): boolean
  /** No field has an error. */
  isValid(): boolean
  isValidating(): boolean
  isSubmitting(): boolean
  /** Valid, not validating, not submitting. */
  canSubmit(): boolean
  submissionAttempts(): number
  submitError(): unknown
  /**
   * Validates everything and calls `onSubmit`. Usable directly as a form's
   * `onSubmit` handler (it prevents the native submit). Resolves with
   * whether the submit ran and succeeded.
   */
  handleSubmit(event?: Event): Promise<boolean>
  /** Back to the defaults, or to `values` (which become the defaults). */
  reset(values?: Values, options?: ResetOptions): void
}

const DEFAULT_ASYNC_DEBOUNCE_MS = 300

function sameValue(a: unknown, b: unknown): boolean {
  return Object.is(a, b) || JSON.stringify(a) === JSON.stringify(b)
}

interface AsyncRun {
  token: number
  timer: number
  /** The timer has fired; the validator is running or done. */
  fired: boolean
  settle: () => void
}

export function createForm<Values extends object>(
  options: FormOptions<Values>,
): Form<Values> {
  const initial: FormState<Values> = {
    values: structuredClone(options.defaultValues),
    defaults: structuredClone(options.defaultValues),
    meta: {},
    submitting: false,
    validating: 0,
    attempts: 0,
    submitError: null,
  }
  const [state, setState] = createStore(initial)

  const names = (): FieldName<Values>[] =>
    // SAFETY: the keys of the values object are exactly the field names.
    Object.keys(state.values) as FieldName<Values>[]

  const asyncRuns = new Map<FieldName<Values>, AsyncRun>()

  const updateMeta = (
    name: FieldName<Values>,
    update: (meta: FieldMeta) => void,
  ) => {
    setState((draft) => {
      update((draft.meta[name] ??= { touched: false, errors: {} }))
    })
  }

  const setError = (
    name: FieldName<Values>,
    source: ErrorSource,
    error: string | undefined,
  ) =>
    updateMeta(name, (meta) => {
      if (error) meta.errors[source] = error
      else delete meta.errors[source]
    })

  /** Stops a pending debounced run; its waiters resolve. */
  const cancelAsync = (name: FieldName<Values>) => {
    const run = asyncRuns.get(name)
    if (!run || run.fired) return
    window.clearTimeout(run.timer)
    setState((draft) => {
      draft.validating -= 1
    })
    run.settle()
  }

  // Values are passed in rather than read back: a store write is visible to
  // reads only after the next flush.
  const runAsync = <Name extends FieldName<Values>>(
    name: Name,
    immediate: boolean,
    value: Values[Name] = state.values[name],
  ): Promise<void> => {
    const validators = options.validators?.[name]
    const validate = validators?.onChangeAsync
    cancelAsync(name)
    if (!validate) return Promise.resolve()
    const token = (asyncRuns.get(name)?.token ?? 0) + 1
    const delay = immediate
      ? 0
      : (validators.onChangeAsyncDebounceMs ?? DEFAULT_ASYNC_DEBOUNCE_MS)
    setState((draft) => {
      draft.validating += 1
    })
    return new Promise((resolve) => {
      const run: AsyncRun = { token, timer: 0, fired: false, settle: resolve }
      run.timer = window.setTimeout(async () => {
        run.fired = true
        let error: string | undefined
        try {
          error = await validate(value)
        } catch {
          // A check that couldn't run doesn't block the form; the server
          // validates again on submit.
          error = undefined
        }
        // A newer run owns the field's error now.
        if (asyncRuns.get(name)?.token === token) setError(name, "async", error)
        setState((draft) => {
          draft.validating -= 1
        })
        resolve()
      }, delay)
      asyncRuns.set(name, run)
    })
  }

  const validateSync = <Name extends FieldName<Values>>(
    name: Name,
    sources: ReadonlyArray<"change" | "blur" | "submit">,
    value: Values[Name] = state.values[name],
  ): boolean => {
    const validators = options.validators?.[name]
    let ok = true
    for (const source of sources) {
      const validate =
        source === "change"
          ? validators?.onChange
          : source === "blur"
            ? validators?.onBlur
            : validators?.onSubmit
      if (!validate) continue
      const error = validate(value)
      setError(name, source, error)
      if (error) ok = false
    }
    return ok
  }

  const errorsOf = (name: FieldName<Values>): string[] => {
    const errors = state.meta[name]?.errors
    if (!errors) return []
    return ERROR_ORDER.flatMap((source) => errors[source] ?? [])
  }

  const isValid = createMemo(() =>
    names().every((name) => errorsOf(name).length === 0),
  )

  const form: Form<Values> = {
    // A getter: reading the store in the component body is an untracked read
    // (and a reset swaps the object).
    get values() {
      return state.values
    },

    setValue(name, value) {
      setState((draft) => {
        draft.values[name] = value
      })
      updateMeta(name, (meta) => {
        meta.touched = true
        delete meta.errors.submit
      })
      if (validateSync(name, ["change"], value))
        void runAsync(name, false, value)
      else {
        cancelAsync(name)
        setError(name, "async", undefined)
      }
    },

    blur(name) {
      updateMeta(name, (meta) => {
        meta.touched = true
      })
      validateSync(name, ["blur"])
    },

    errors: errorsOf,

    shownErrors(name) {
      const show = state.meta[name]?.touched || state.attempts > 0
      return show ? errorsOf(name) : undefined
    },

    shownError: (name) => form.shownErrors(name)?.[0],

    touched: (name) => state.meta[name]?.touched ?? false,

    dirty: (name) => !sameValue(state.values[name], state.defaults[name]),

    isDirty: () => names().some((name) => form.dirty(name)),

    isValid,
    isValidating: () => state.validating > 0,
    isSubmitting: () => state.submitting,
    canSubmit: () => isValid() && state.validating === 0 && !state.submitting,
    submissionAttempts: () => state.attempts,
    submitError: () => state.submitError,

    async handleSubmit(event) {
      event?.preventDefault()
      event?.stopPropagation()
      if (state.submitting) return false
      setState((draft) => {
        draft.attempts += 1
        draft.submitError = null
      })
      let ok = true
      for (const name of names()) {
        updateMeta(name, (meta) => {
          meta.touched = true
        })
        if (!validateSync(name, ["change", "blur", "submit"])) ok = false
      }
      // A sync failure already decides it; otherwise wait for the
      // server-side checks, run now without their debounce.
      if (ok) {
        await Promise.all(names().map((name) => runAsync(name, true)))
        flush()
        ok = names().every((name) => errorsOf(name).length === 0)
      }
      if (!ok) return false

      setState((draft) => {
        draft.submitting = true
      })
      try {
        await options.onSubmit(snapshot(state.values), form)
        return true
      } catch (cause) {
        setState((draft) => {
          draft.submitError = cause
        })
        return false
      } finally {
        setState((draft) => {
          draft.submitting = false
        })
      }
    },

    reset(values, resetOptions) {
      for (const name of names()) cancelAsync(name)
      const next = structuredClone(values ?? snapshot(state.defaults))
      setState((draft) => {
        Object.assign(draft.values, next)
        if (values && !resetOptions?.keepDefaultValues)
          Object.assign(draft.defaults, structuredClone(values))
        draft.meta = {}
        draft.attempts = 0
        draft.submitError = null
      })
    },
  }

  return form
}
