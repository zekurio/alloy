/**
 * Dialog and drawer footers render outline and secondary buttons as quiet
 * text buttons, so the primary action is the only filled control.
 */
export const MODAL_FOOTER_BUTTON_CLASS_NAME =
  "[&_[data-slot=button][data-variant=outline]]:!border-transparent [&_[data-slot=button][data-variant=outline]]:!bg-transparent [&_[data-slot=button][data-variant=outline]]:!text-foreground-muted [&_[data-slot=button][data-variant=outline]]:hover:!bg-surface-raised [&_[data-slot=button][data-variant=outline]]:hover:!text-foreground [&_[data-slot=button][data-variant=secondary]]:!border-transparent [&_[data-slot=button][data-variant=secondary]]:!bg-transparent [&_[data-slot=button][data-variant=secondary]]:!text-foreground-muted [&_[data-slot=button][data-variant=secondary]]:hover:!bg-surface-raised [&_[data-slot=button][data-variant=secondary]]:hover:!text-foreground"

/**
 * Modal backdrops tint and soften the page with the theme background, so the
 * layer beneath reads as context without competing with the dialog.
 */
export const MODAL_OVERLAY_CLASS_NAME =
  "bg-background/85 backdrop-blur-md supports-[backdrop-filter]:bg-background/75"
