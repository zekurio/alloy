import { cn } from "@/ui/lib/utils"

type GameLogoVariant = "card" | "header"

type GameLogoProps = {
  src: string
  name: string
  variant: GameLogoVariant
  loading?: "eager" | "lazy"
  onError?: () => void
}

const logoClasses = {
  card: "h-12 max-w-[80%] object-center sm:h-14",
  header: "h-14 max-w-[min(24rem,58vw)] object-left sm:h-16",
} satisfies Record<GameLogoVariant, string>

export function GameLogo(props: GameLogoProps) {
  return (
    <img
      src={props.src}
      alt={props.name}
      class={cn(
        "block w-auto shrink object-contain drop-shadow-[0_2px_12px_oklch(0_0_0_/_0.65)]",
        logoClasses[props.variant],
      )}
      loading={props.loading}
      decoding="async"
      onError={() => props.onError?.()}
    />
  )
}
