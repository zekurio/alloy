import type { JSX } from "@solidjs/web"

/**
 * A heading and description over one step of a sign-in page (enroll,
 * recover, recovery key), as each legacy page wrote it inline.
 */
export function AuthStep(props: {
  title: string
  description: string
  children?: JSX.Element
}) {
  return (
    <>
      <div class="mb-8 space-y-1.5">
        <h2 class="text-foreground text-2xl font-semibold tracking-[-0.02em]">
          {props.title}
        </h2>
        <p class="text-foreground-muted text-sm">{props.description}</p>
      </div>
      {props.children}
    </>
  )
}
