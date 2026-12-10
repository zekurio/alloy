import { getRuntimeLocale, localeToLanguageTag, t } from "@alloy/i18n"
import type { ComponentProps } from "@solidjs/web"
import {
  CalendarDay,
  CalendarGrid,
  CalendarHeading,
  CalendarNext,
  CalendarPrevious,
  CalendarWeekday,
  CalendarWeekdays,
  CalendarWeeks,
  DatePicker as DatePickerRoot,
  DatePickerContent,
  DatePickerPreset,
  DatePickerTrigger,
} from "@ui-sdk/solid/date-picker"
import { createMemo, createSignal, omit, Show } from "solid-js"

import { Button } from "@/ui/components/button"
import { POPUP_MOTION_CLASS_NAME } from "@/ui/components/popover"
import { CalendarIcon, ChevronLeftIcon, ChevronRightIcon } from "@/ui/icons"
import { buttonVariants } from "@/ui/lib/button-variants"
import { fieldControlClassName } from "@/ui/lib/field-control"
import { cn } from "@/ui/lib/utils"

type DatePickerProps = Omit<
  ComponentProps<"button">,
  "children" | "onChange" | "value" | "class"
> & {
  id?: string
  value: string
  onValueChange: (value: string) => void
  class?: string
}

type WeekInfo = {
  firstDay?: number
}

type LocaleWithWeekInfo = Intl.Locale & {
  getWeekInfo?: () => WeekInfo
  /** Pre-standard accessor form, the only one in Chrome before 130. */
  weekInfo?: WeekInfo
}

function getFirstDayOfWeek(languageTag: string): number {
  // SAFETY: Both week info members are optional, so Locale objects from
  // engines without them also satisfy this view.
  const locale = new Intl.Locale(languageTag) as LocaleWithWeekInfo
  const firstDay = (locale.getWeekInfo?.() ?? locale.weekInfo)?.firstDay ?? 1
  return firstDay === 7 ? 0 : firstDay
}

function padDatePart(value: number): string {
  return String(value).padStart(2, "0")
}

function todayValue(): string {
  const date = new Date()
  return `${date.getFullYear()}-${padDatePart(date.getMonth() + 1)}-${padDatePart(date.getDate())}`
}

/** Parses a strict `YYYY-MM-DD` value as a local date, rejecting overflow. */
function parseDateValue(value: string): Date | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value)
  if (!match) return null

  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const date = new Date(year, month - 1, day)

  if (
    date.getFullYear() !== year ||
    date.getMonth() !== month - 1 ||
    date.getDate() !== day
  ) {
    return null
  }

  return date
}

const STEP_BUTTON_CLASS_NAME = buttonVariants({
  variant: "ghost",
  size: "icon-sm",
})

const DAY_CLASS_NAME = cn(
  "size-8 rounded-md p-0 text-center align-middle",
  "text-sm leading-none text-foreground outline-none select-none",
  "transition-[background-color,color,box-shadow]",
  "duration-[var(--duration-fast)] ease-[var(--ease-out)]",
  "cursor-pointer hover:bg-accent/15 focus-visible:bg-accent/15",
  "focus-visible:ring-2 focus-visible:ring-accent-border/30",
  "data-outside:text-muted-foreground",
  "data-today:ring-1 data-today:ring-accent-border",
  "data-selected:bg-accent data-selected:text-accent-foreground",
  "data-selected:ring-0 data-selected:hover:bg-accent-hover",
  "data-disabled:pointer-events-none data-disabled:opacity-50",
)

/**
 * Trigger-only date picker: the button shows the chosen date and opens a
 * calendar. Values are `YYYY-MM-DD`, with `""` for no date.
 */
function DatePicker(props: DatePickerProps) {
  const rest = omit(props, "id", "value", "onValueChange", "class", "disabled")
  const [open, setOpen] = createSignal(false)

  const languageTag = createMemo(() => localeToLanguageTag(getRuntimeLocale()))
  const triggerFormat = createMemo(
    () =>
      new Intl.DateTimeFormat(languageTag(), {
        day: "2-digit",
        month: "2-digit",
        year: "numeric",
      }),
  )
  const selectedDate = createMemo(() => parseDateValue(props.value))

  function commit(nextValue: string) {
    props.onValueChange(nextValue)
    setOpen(false)
  }

  return (
    <DatePickerRoot
      value={selectedDate() ? props.value : null}
      onValueChange={(next) => {
        props.onValueChange(typeof next === "string" ? next : "")
      }}
      open={open()}
      onOpenChange={(next) => setOpen(next)}
      closeOnSelect
      disabled={Boolean(props.disabled)}
      locale={languageTag()}
      weekStartsOn={getFirstDayOfWeek(languageTag())}
      weekdayFormat="short"
      fixedWeeks
      showOutsideDays
    >
      <DatePickerTrigger
        render={(triggerProps) => (
          <button
            {...rest}
            {...triggerProps}
            id={props.id}
            type="button"
            class={cn(
              fieldControlClassName,
              "flex h-9 w-full items-center justify-between gap-2 px-3",
              "text-base whitespace-nowrap select-none sm:h-8 sm:text-sm",
              "disabled:pointer-events-none",
              "[&_svg]:pointer-events-none [&_svg]:shrink-0",
              "[&_svg:not([class*='size-'])]:size-4",
              props.class,
            )}
          />
        )}
      >
        <span
          class={cn(
            "min-w-0 flex-1 truncate text-left leading-4",
            !selectedDate() && "text-muted-foreground",
          )}
        >
          {(() => {
            const date = selectedDate()
            return date ? triggerFormat().format(date) : t("Choose date")
          })()}
        </span>
        <CalendarIcon class="text-muted-foreground size-4" />
      </DatePickerTrigger>
      <DatePickerContent
        align="start"
        side="bottom"
        sideOffset={4}
        class={cn(
          "z-50 flex w-72 origin-(--transform-origin) flex-col gap-3 rounded-lg bg-popover p-2.5 text-sm text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-hidden",
          POPUP_MOTION_CLASS_NAME,
        )}
      >
        <div class="flex items-center justify-between gap-2">
          <CalendarPrevious
            class={STEP_BUTTON_CLASS_NAME}
            aria-label={t("Previous month")}
          >
            <ChevronLeftIcon />
          </CalendarPrevious>
          <CalendarHeading class="text-sm font-medium capitalize" />
          <CalendarNext
            class={STEP_BUTTON_CLASS_NAME}
            aria-label={t("Next month")}
          >
            <ChevronRightIcon />
          </CalendarNext>
        </div>

        <CalendarGrid class="w-full border-separate border-spacing-1 text-center">
          <CalendarWeekdays>
            {(index) => (
              <CalendarWeekday
                index={index}
                class="text-muted-foreground h-7 text-xs font-medium"
              />
            )}
          </CalendarWeekdays>
          <CalendarWeeks>
            {(cell) => <CalendarDay value={cell.date} class={DAY_CLASS_NAME} />}
          </CalendarWeeks>
        </CalendarGrid>

        <div class="border-border flex items-center justify-between border-t pt-2">
          <Show when={selectedDate()} fallback={<span />}>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => commit("")}
            >
              {t("Clear date")}
            </Button>
          </Show>
          <DatePickerPreset
            value={todayValue()}
            render={(presetProps) => (
              <Button
                {...presetProps}
                type="button"
                variant="accent-outline"
                size="sm"
              />
            )}
          >
            {t("Today")}
          </DatePickerPreset>
        </div>
      </DatePickerContent>
    </DatePickerRoot>
  )
}

export { DatePicker }
