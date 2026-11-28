//! `@alloy/ui`'s `DatePicker`: a field-styled trigger showing the date and a
//! month calendar in a popover. Values are "YYYY-MM-DD", or empty for none.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use time::{Date, Month, OffsetDateTime};

use super::popover;
use crate::i18n::{Locale, locale, t};
use crate::theme::ActivePalette;
use crate::ui::menu::Popup;
use crate::ui::{Button, ButtonSize, RADIUS_LG, RADIUS_MD, TextScale, icon_sized};

/// Reports a picked date as `YYYY-MM-DD`, or empty when cleared.
type OnChange = Rc<dyn Fn(String, &mut Window, &mut App)>;

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
/// Sunday first, as `Date::weekday().number_days_from_sunday()` counts.
const WEEKDAYS_EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const WEEKDAYS_DE: [&str; 7] = ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."];

struct PickerState {
    popup: Popup,
    /// The first day of the month the calendar shows.
    month: Date,
}

#[derive(IntoElement)]
pub struct DatePicker {
    id: ElementId,
    value: String,
    on_change: Option<OnChange>,
}

impl DatePicker {
    pub fn new(id: impl Into<ElementId>, value: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            on_change: None,
        }
    }

    pub fn on_change(mut self, handler: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for DatePicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let selected = parse(&self.value);
        let today = today();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| PickerState {
            popup: Popup::default(),
            month: month_start(selected.unwrap_or(today)),
        });
        let open = state.read(cx).popup.is_open();
        let month = state.read(cx).month;
        let label = selected.map(trigger_label);
        let hover_border = p.border_strong;
        let hover_bg = p.surface_raised;
        let trigger_state = state.clone();
        let trigger = div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(32.))
            .w_full()
            .px_3()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(if open { p.accent_border } else { p.border })
            .bg(if open { p.surface_raised } else { p.input })
            .fs_sm()
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |style| style.border_color(hover_border).bg(hover_bg))
            .on_click(move |_, _, cx| {
                trigger_state.update(cx, |state, cx| {
                    state.popup.toggle();
                    if state.popup.is_open() {
                        state.month = month_start(selected.unwrap_or(today));
                    }
                    cx.notify();
                });
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if label.is_some() {
                        p.foreground
                    } else {
                        p.foreground_muted
                    })
                    .child(label.unwrap_or_else(|| t("Choose date").to_string())),
            )
            .child(icon_sized("calendar", 16., p.foreground_muted));
        let commit = {
            let state = state.clone();
            let on_change = self.on_change.clone();
            Rc::new(move |value: String, window: &mut Window, cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.popup.dismiss();
                    cx.notify();
                });
                if let Some(handler) = &on_change {
                    handler(value, window, cx);
                }
            })
        };
        div().relative().w_full().child(trigger).when(open, |this| {
            let dismiss_state = state.clone();
            this.child(popover::below(
                "date-picker-popover",
                calendar(month, selected, today, state.clone(), commit, cx),
                move |_, cx| {
                    dismiss_state.update(cx, |state, cx| {
                        state.popup.dismiss();
                        cx.notify();
                    })
                },
            ))
        })
    }
}

/// The popover: month navigation, the 6-week grid, and Clear and Today.
fn calendar(
    month: Date,
    selected: Option<Date>,
    today: Date,
    state: Entity<PickerState>,
    commit: OnChange,
    cx: &App,
) -> Div {
    let p = cx.palette().clone();
    let first_weekday: u8 = if locale() == Locale::De { 1 } else { 0 };
    let offset = (month.weekday().number_days_from_sunday() + 7 - first_weekday) % 7;
    let start = month - time::Duration::days(offset as i64);
    let weekdays = if locale() == Locale::De {
        WEEKDAYS_DE
    } else {
        WEEKDAYS_EN
    };
    let months = if locale() == Locale::De {
        MONTHS_DE
    } else {
        MONTHS_EN
    };
    let step = |delta: i32| {
        let state = state.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            state.update(cx, |state, cx| {
                state.month = add_months(state.month, delta);
                cx.notify();
            })
        }
    };
    let hover = p.accent.opacity(0.15);
    let accent_hover = p.accent_hover;
    let days = (0..42).map(|index| {
        let date = start + time::Duration::days(index);
        let is_selected = selected == Some(date);
        let commit = commit.clone();
        div()
            .id(("day", index as usize))
            .flex()
            .items_center()
            .justify_center()
            .size_8()
            .rounded(px(RADIUS_MD))
            .fs_sm()
            .cursor_pointer()
            .text_color(if date.month() != month.month() {
                p.foreground_muted
            } else {
                p.foreground
            })
            .when(date == today && !is_selected, |this| {
                this.border_1().border_color(p.accent_border)
            })
            .map(|this| {
                if is_selected {
                    this.bg(p.accent)
                        .text_color(p.accent_foreground)
                        .hover(move |style| style.bg(accent_hover))
                } else {
                    this.hover(move |style| style.bg(hover))
                }
            })
            .on_click(move |_, window, cx| commit(serialize(date), window, cx))
            .child(date.day().to_string())
    });
    let mut days = days.collect::<Vec<_>>().into_iter();
    let clear = commit.clone();
    popover::panel(288., cx)
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    Button::new("date-previous")
                        .ghost()
                        .size(ButtonSize::IconSm)
                        .icon("chevron-left")
                        .tooltip(t("Previous month"))
                        .on_click(step(-1)),
                )
                .child(div().fs_sm().medium().child(format!(
                    "{} {}",
                    months[month.month() as usize - 1],
                    month.year()
                )))
                .child(
                    Button::new("date-next")
                        .ghost()
                        .size(ButtonSize::IconSm)
                        .icon("chevron-right")
                        .tooltip(t("Next month"))
                        .on_click(step(1)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().flex().justify_between().children((0..7).map(|index| {
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w_8()
                        .h_7()
                        .fs_xs()
                        .medium()
                        .text_color(p.foreground_muted)
                        .child(weekdays[(first_weekday as usize + index) % 7])
                })))
                .children((0..6).map(|_| {
                    div()
                        .flex()
                        .justify_between()
                        .children(days.by_ref().take(7))
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt_2()
                .border_t_1()
                .border_color(p.border)
                .child(match selected {
                    Some(_) => Button::new("date-clear")
                        .ghost()
                        .small()
                        .label(t("Clear date"))
                        .on_click(move |_, window, cx| clear(String::new(), window, cx))
                        .into_any_element(),
                    None => div().into_any_element(),
                })
                .child(
                    Button::new("date-today")
                        .accent_outline()
                        .small()
                        .label(t("Today"))
                        .on_click(move |_, window, cx| commit(serialize(today), window, cx)),
                ),
        )
}

fn today() -> Date {
    OffsetDateTime::now_local()
        .unwrap_or_else(|_| OffsetDateTime::now_utc())
        .date()
}

fn month_start(date: Date) -> Date {
    date.replace_day(1).unwrap_or(date)
}

fn add_months(month: Date, delta: i32) -> Date {
    let index = month.year() * 12 + month.month() as i32 - 1 + delta;
    let (year, month) = (index.div_euclid(12), index.rem_euclid(12) as u8 + 1);
    Month::try_from(month)
        .ok()
        .and_then(|month| Date::from_calendar_date(year, month, 1).ok())
        .unwrap_or_else(today)
}

/// `parseDateValue`: "YYYY-MM-DD" naming a real day.
pub fn parse(value: &str) -> Option<Date> {
    let mut parts = value.splitn(3, '-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
    Date::from_calendar_date(year.parse().ok()?, month, day.parse().ok()?).ok()
}

pub fn serialize(date: Date) -> String {
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    )
}

/// The trigger's `2-digit` day and month: 11/27/2026, or 27.11.2026.
fn trigger_label(date: Date) -> String {
    let (day, month, year) = (date.day(), date.month() as u8, date.year());
    match locale() {
        Locale::De => format!("{day:02}.{month:02}.{year}"),
        Locale::En => format!("{month:02}/{day:02}/{year}"),
    }
}
