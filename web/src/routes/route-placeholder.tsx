import type { JSX } from "@solidjs/web"
import { For, Show } from "solid-js"

/**
 * Stand-in body of a route whose screen is not ported yet: the route's name
 * and what it was handed. The route module around it is final (file name,
 * params, search parsing); replace only the body with the real screen.
 * Not translated on purpose: it never ships in a finished screen.
 */
export function RoutePlaceholder(props: {
  route: string
  /** What to show, as `[label, value]` pairs. */
  values?: ReadonlyArray<readonly [string, unknown]>
  children?: JSX.Element
}) {
  return (
    <section
      data-route-placeholder={props.route}
      class="border-border text-foreground-muted m-4 flex flex-col gap-2 rounded-lg border border-dashed p-4 font-mono text-xs"
    >
      <p class="text-foreground text-sm font-semibold">
        Placeholder: {props.route}
      </p>
      <Show when={props.values}>
        {(values) => (
          <dl class="grid grid-cols-[max-content_1fr] gap-x-3 gap-y-1">
            <For each={values()} keyed={([name]) => name}>
              {(entry) => (
                <>
                  <dt>{entry()[0]}</dt>
                  <dd class="text-foreground break-all">
                    {JSON.stringify(entry()[1]) ?? "undefined"}
                  </dd>
                </>
              )}
            </For>
          </dl>
        )}
      </Show>
      {props.children}
    </section>
  )
}
