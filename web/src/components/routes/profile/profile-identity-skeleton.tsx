import { PROFILE_PAGE_BANNER_HEIGHT_CLASS } from "@/lib/banner-layout"
import { Skeleton } from "@/ui/components/skeleton"
import { cn } from "@/ui/lib/utils"

export function ProfileIdentitySkeleton() {
  return (
    <div class="flex w-full flex-col">
      {/* Banner skeleton */}
      <div
        class={cn(PROFILE_PAGE_BANNER_HEIGHT_CLASS, "bg-surface-raised w-full")}
      />

      {/* Profile info bar skeleton */}
      <div class="px-4 pb-3 sm:pb-4 md:px-6">
        <div class="flex items-start gap-3 sm:gap-4">
          {/* Avatar skeleton */}
          <Skeleton
            class={cn(
              "ring-background !size-16 shrink-0 rounded-full ring-[3px]",
              "sm:!size-24 sm:ring-4",
              "-mt-8 sm:-mt-12",
            )}
          />

          {/* Text skeletons */}
          <div class="flex min-w-0 flex-1 flex-col gap-1.5 pt-2 sm:pt-2.5">
            <div class="flex items-baseline gap-2">
              <Skeleton class="h-5 w-32 sm:h-7 sm:w-40" />
              <Skeleton class="h-4 w-20" />
            </div>
            <Skeleton class="h-4 w-44" />
          </div>
        </div>
      </div>
    </div>
  )
}
