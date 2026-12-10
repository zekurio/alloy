import { query } from "@solidjs/router"
import type { JSX } from "@solidjs/web"
import type { Accessor } from "solid-js"
import { createContext, createMemo, createSignal, useContext } from "solid-js"

import { api } from "@/api/client"
import type { AdminConfig } from "@/api/schema.gen"
import { createForm, type Form, type FormOptions } from "@/lib/form"
import { reloadPublicConfig } from "@/lib/public-config"
import { refreshAfterWrite } from "@/lib/refresh-after-write"

import type { SettingsSaveForm } from "./settings-save-context"

/** The admin runtime config (`getAdminConfig`). */
export const getAdminConfig = query(() => api.getAdminConfig(), "adminConfig")

interface ApplyOptions {
  /** The write changed what the public auth config exposes. */
  authConfigChanged?: boolean
}

interface AdminConfigContextValue {
  /**
   * The loaded config. Async: read it under `<Loading>`; a failed load goes
   * to the nearest `<Errored>`. Panels pass the value down as a prop.
   */
  config: Accessor<AdminConfig>
  /**
   * Adopts the whole config a write answered with, so every panel follows
   * the saved values without a refetch.
   */
  apply: (updated: AdminConfig, options?: ApplyOptions) => void
}

const AdminConfigContext = createContext<AdminConfigContextValue>()

export function AdminConfigProvider(props: { children?: JSX.Element }) {
  // The query is the source of truth; panels write saved configs back
  // through `apply` rather than keeping a shadow copy each. A revalidated
  // query replaces what was applied.
  const [config, setConfig] = createSignal<AdminConfig>(() => getAdminConfig())

  const apply = (updated: AdminConfig, options?: ApplyOptions) => {
    setConfig(updated)
    // A panel mounted again soon reads the cache; keep it on the saved value.
    query.set(getAdminConfig.keyFor(), updated)
    if (options?.authConfigChanged) refreshAuthConfig()
  }

  return (
    <AdminConfigContext value={{ config, apply }}>
      {props.children}
    </AdminConfigContext>
  )
}

/** The enclosing {@link AdminConfigProvider}'s config. Throws outside one. */
export function useAdminConfigContext(): AdminConfigContextValue {
  return useContext(AdminConfigContext)
}

export interface AdminConfigMutation<TVariables> {
  /** Saves; a failure lands in `error()`. */
  mutate: (variables: TVariables) => void
  /** Saves and resolves with the saved config; rejects on failure. */
  mutateAsync: (variables: TVariables) => Promise<AdminConfig>
  isPending: Accessor<boolean>
  /** The variables of the save in flight, or of the last one. */
  variables: Accessor<TVariables | undefined>
  /** The last save's failure, cleared when the next save starts. */
  error: Accessor<unknown>
}

/**
 * Saves part of the runtime config. The server answers with the whole config,
 * which replaces the copy the panels read. `authConfigChanged` also
 * refreshes the public auth config the rest of the app reads.
 */
export function useAdminConfigMutation<TVariables>(
  mutationFn: (variables: TVariables) => Promise<AdminConfig>,
  options: ApplyOptions = {},
): AdminConfigMutation<TVariables> {
  const context = useContext(AdminConfigContext)
  const [isPending, setPending] = createSignal(false)
  const [variables, setVariables] = createSignal<TVariables | undefined>()
  const [error, setError] = createSignal<unknown>(null)

  const mutateAsync = async (next: TVariables): Promise<AdminConfig> => {
    // A function value would be read as an updater.
    setVariables(() => next)
    setError(null)
    setPending(true)
    try {
      const updated = await mutationFn(next)
      context.apply(updated, options)
      return updated
    } catch (cause) {
      setError(() => cause)
      throw cause
    } finally {
      setPending(false)
    }
  }

  return {
    mutate: (next) => {
      mutateAsync(next).catch(() => {
        // Reported through `error()`.
      })
    },
    mutateAsync,
    isPending,
    variables,
    error,
  }
}

export interface SavedForm<Values> {
  /** The current form; a new one replaces it when the saved slice changes. */
  form: Accessor<Form<Values>>
  /** A stable handle on the current form, for `useSettingsSaveBar`. */
  saveForm: SettingsSaveForm
}

/**
 * A settings form over one slice of the saved config. The form starts from
 * the slice and is built again whenever the slice changes (the save's
 * answer, a refetch), so it always compares with and discards to the saved
 * values. A save elsewhere that leaves the slice equal (another panel, a
 * switch in the same panel) keeps its edits.
 */
export function createSavedForm<Values extends object>(
  saved: () => Values,
  options: Omit<FormOptions<Values>, "defaultValues">,
): SavedForm<Values> {
  const defaults = createMemo(saved, {
    equals: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  })
  const form = createMemo(() =>
    createForm({ ...options, defaultValues: defaults() }),
  )
  return {
    form,
    saveForm: {
      handleSubmit: () => form().handleSubmit(),
      reset: () => form().reset(),
      submitError: () => form().submitError(),
      isSubmitting: () => form().isSubmitting(),
    },
  }
}

/**
 * Reloads the public auth config, so sign-in options and browse guards
 * follow a saved change right away (the route guard re-runs on its change).
 */
function refreshAuthConfig(): void {
  void refreshAfterWrite("admin-config", async () => {
    await reloadPublicConfig()
  })
}

export type { AdminConfigContextValue }
