import type { JSX } from "@solidjs/web"
import { omit } from "solid-js"

import { DrawerHandle } from "@/ui/components/drawer"
import { cn } from "@/ui/lib/utils"

export const mobileDrawerContentClass =
  "max-h-[92dvh] border-t-white/[0.08] bg-surface text-foreground"

export function MobileDrawerHandle(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  return (
    <DrawerHandle
      class={cn(
        "bg-foreground/20 mx-auto mt-2 mb-1 h-1 w-10 shrink-0 rounded-full",
        props.class,
      )}
      {...rest}
    />
  )
}
