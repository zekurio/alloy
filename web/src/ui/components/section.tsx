import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cn } from "@/ui/lib/utils"

function Section(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="section"
      class={cn("flex flex-col", props.class)}
      {...rest}
    />
  )
}

function SectionContent(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="section-content"
      class={cn("py-4", props.class)}
      {...rest}
    />
  )
}

export { Section, SectionContent }
