import type { ComponentProps } from "@solidjs/web"
import {
  Checkbox as CheckboxPrimitive,
  CheckboxIndicator,
} from "@ui-sdk/solid/checkbox"
import { omit } from "solid-js"

import { CheckIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

function CheckboxRoot(
  props: Omit<ComponentProps<typeof CheckboxPrimitive>, "class"> & {
    class?: string
  },
) {
  const rest = omit(props, "class")
  return (
    <CheckboxPrimitive
      class={cn(
        "peer relative flex size-4 shrink-0 items-center justify-center rounded-[4px] border border-neutral-500 transition-colors outline-none group-has-disabled/field:opacity-50 after:absolute after:-inset-x-3 after:-inset-y-2 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 aria-invalid:aria-checked:border-primary dark:bg-input/30 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40 data-checked:border-primary data-checked:bg-primary data-checked:text-primary-foreground dark:data-checked:bg-primary",
        props.class,
      )}
      {...rest}
    >
      <CheckboxIndicator class="grid place-content-center text-current transition-none [&>svg]:size-3.5">
        <CheckIcon />
      </CheckboxIndicator>
    </CheckboxPrimitive>
  )
}

export { CheckboxRoot as Checkbox }
