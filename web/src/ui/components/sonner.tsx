import { t } from "@alloy/i18n"
import type { ComponentProps } from "@solidjs/web"
import {
  Toast,
  ToastAction,
  ToastClose,
  ToastDescription,
  ToastRegion,
  ToastTitle,
} from "@ui-sdk/solid/toast"
import { Match, omit, Show, Switch } from "solid-js"

import {
  CircleCheckIcon,
  InfoIcon,
  Loader2Icon,
  OctagonXIcon,
  TriangleAlertIcon,
  XIcon,
} from "@/ui/icons"
import { cssVariables } from "@/ui/lib/css-properties"
import { appToaster } from "@/ui/lib/toast"
import { cn, type WithClass } from "@/ui/lib/utils"

type ToasterProps = Omit<
  WithClass<ComponentProps<typeof ToastRegion>>,
  "children" | "toaster"
>

/**
 * Shows the toasts `toast` from lib/toast queues: bottom-right, up to five,
 * stacked behind the newest until the stack is hovered or focused. Mount it
 * once at the app root. The look lives with the `.alloy-toast*` rules in
 * styles/globals.css.
 */
function AlloyToaster(props: ToasterProps) {
  const rest = omit(props, "class", "style")

  return (
    <ToastRegion
      toaster={appToaster}
      side="bottom"
      align="end"
      maxVisible={5}
      class={cn("toaster group alloy-toaster", props.class)}
      style={cssVariables({
        "--width": "380px",
        "font-family": "var(--font-sans)",
      })}
      {...rest}
    >
      {(toast) => (
        <Toast class="alloy-toast">
          <Show when={toast.type !== "default"}>
            <span data-icon="" class="alloy-toast-icon">
              <Switch>
                <Match when={toast.type === "success"}>
                  <CircleCheckIcon class="size-4" />
                </Match>
                <Match when={toast.type === "info"}>
                  <InfoIcon class="size-4" />
                </Match>
                <Match when={toast.type === "warning"}>
                  <TriangleAlertIcon class="size-4" />
                </Match>
                <Match when={toast.type === "error"}>
                  <OctagonXIcon class="size-4" />
                </Match>
                <Match when={toast.type === "loading"}>
                  <Loader2Icon class="size-4 animate-spin" />
                </Match>
              </Switch>
            </span>
          </Show>
          <div data-content="">
            <ToastTitle class="alloy-toast-title" />
            <ToastDescription class="alloy-toast-description" />
          </div>
          <Show when={toast.action}>
            <ToastAction class="alloy-toast-action" />
          </Show>
          <ToastClose class="alloy-toast-close" aria-label={t("Close")}>
            <XIcon class="size-3" stroke-width={2.25} />
          </ToastClose>
        </Toast>
      )}
    </ToastRegion>
  )
}

export { AlloyToaster as Toaster }
