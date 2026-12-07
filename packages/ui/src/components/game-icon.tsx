import { useImageLoaded } from "@alloy/ui/hooks/use-image-loaded"
import { cn } from "@alloy/ui/lib/utils"
import { cva, type VariantProps } from "class-variance-authority"
import { Gamepad2Icon } from "lucide-react"
import type { ComponentProps } from "react"

const gameIconVariants = cva(
  "text-foreground-faint inline-flex shrink-0 items-center justify-center overflow-hidden rounded-sm",
  {
    variants: {
      size: {
        sm: "size-[18px]",
        md: "size-4",
        lg: "size-5",
      },
      // A neutral tile behind inline icons, so dark art still shows on dark
      // chips and a square logo never reads as a checkbox.
      framed: {
        true: "rounded-[5px] bg-white/[0.07] p-[2px] ring-1 ring-white/10 ring-inset",
        false: "",
      },
    },
    compoundVariants: [
      { size: "sm", framed: true, class: "size-5" },
      { size: "md", framed: true, class: "size-[18px]" },
    ],
    defaultVariants: { size: "md", framed: false },
  },
)

interface GameIconProps
  extends
    Omit<ComponentProps<"span">, "children">,
    VariantProps<typeof gameIconVariants> {
  src: string | null | undefined
  name: string
}

// Missing and broken artwork share a neutral fallback. Neither state paints
// a background, so wide logo slots don't become colored rectangles.
function GameIcon({
  src,
  name,
  size,
  framed,
  className,
  ...props
}: GameIconProps) {
  const image = useImageLoaded(src)
  const ok = image.status !== "error"

  return (
    <span
      aria-hidden
      title={name}
      className={cn(gameIconVariants({ size, framed }), className)}
      {...props}
      data-slot="game-icon"
    >
      {src && ok ? (
        <img
          ref={image.ref}
          src={src}
          alt=""
          className="block size-full rounded-[3px] object-contain"
          onLoad={image.markLoaded}
          onError={image.markError}
        />
      ) : (
        <Gamepad2Icon className="size-full max-h-8 max-w-8" aria-hidden />
      )}
    </span>
  )
}

export { GameIcon }
