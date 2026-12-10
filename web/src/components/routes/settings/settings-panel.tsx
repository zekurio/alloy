import type { JSX } from "@solidjs/web"
import { children, Show } from "solid-js"

import { useRegisterSettingsSection } from "@/components/routes/settings/settings-sections-context"

/**
 * Stacks the subsections of a panel. Sections are separated by whitespace and
 * heading weight alone: the only rules in a panel are the hairlines between
 * adjacent rows, so every visible divider has the same spacing around it.
 */
export function SettingsSections(props: {
  children?: JSX.Element
  class?: string
}) {
  return (
    <div class={["flex flex-col gap-10", props.class]}>{props.children}</div>
  )
}

/**
 * A titled block within a settings page. Registers itself with
 * {@link SettingsSectionsProvider} so the sidebar can list it under the active
 * category, which is why `id` has to be stable and unique within its panel.
 */
export function SettingsSubsection(props: {
  id: string
  title: JSX.Element
  /**
   * Keeps the title for the sidebar and assistive tech but doesn't print
   * it, for a panel whose only section would repeat the panel's heading.
   */
  titleHidden?: boolean
  /** Sidebar label; defaults to `title` when that is plain text. */
  navLabel?: string
  description?: JSX.Element
  /** Optional button for the section, e.g. the one that adds to its list. */
  action?: JSX.Element
  children?: JSX.Element
}) {
  const register = useRegisterSettingsSection(
    () => props.id,
    () =>
      props.navLabel ?? (typeof props.title === "string" ? props.title : null),
  )
  const description = children(() => props.description)

  return (
    <section
      id={`settings-section-${props.id}`}
      ref={register}
      class="flex scroll-mt-6 flex-col gap-4 sm:scroll-mt-8"
    >
      <SettingsIntro action={props.action}>
        <h3
          class={[
            "text-foreground text-lg font-semibold tracking-[var(--tracking-tight)]",
            { "sr-only": props.titleHidden ?? false },
          ]}
        >
          {props.title}
        </h3>
        <Show when={description()}>
          <p class="text-foreground-dim">{description()}</p>
        </Show>
      </SettingsIntro>
      {props.children}
    </section>
  )
}

/**
 * Copy with the button that acts on what it describes, such as a section's
 * heading and description and its create button. In a narrow panel the button
 * takes the full row under the copy, so its label never fights the text for
 * width; once the panel has room it moves beside the copy, centered on all of
 * it. Section actions use the secondary button style; primary is reserved for
 * submitting a dialog or the save bar.
 */
export function SettingsIntro(props: {
  children?: JSX.Element
  action?: JSX.Element
}) {
  // Resolved once: a `<Show>` reading `props.children` twice would build the
  // elements twice.
  const copy = children(() => props.children)
  const action = children(() => props.action)
  return (
    <div class="text-foreground-muted @container">
      <div class="flex flex-col gap-3 @xl:flex-row @xl:items-center @xl:justify-between @xl:gap-6">
        <Show when={copy()}>
          <div class="flex min-w-0 flex-col gap-1 text-sm">{copy()}</div>
        </Show>
        <Show when={action()}>
          <div class="shrink-0 [&>button]:w-full @xl:[&>button]:w-auto">
            {action()}
          </div>
        </Show>
      </div>
    </div>
  )
}
