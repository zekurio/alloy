//! `@alloy/ui`'s `FeedbackButton`: a button that shows its action's outcome
//! on itself, as a spinner while pending, a check once done, and an alert
//! icon after a failure.

use gpui_kit::SharedString;

use crate::ui::Button;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FeedbackState {
    #[default]
    Idle,
    Pending,
    Success,
    Error,
}

/// The labels for each state; a missing one falls back to `idle`.
pub struct FeedbackLabels {
    pub icon: Option<&'static str>,
    pub idle: SharedString,
    pub pending: Option<SharedString>,
    pub success: Option<SharedString>,
    pub error: Option<SharedString>,
}

impl FeedbackLabels {
    pub fn new(idle: impl Into<SharedString>) -> Self {
        Self {
            icon: None,
            idle: idle.into(),
            pending: None,
            success: None,
            error: None,
        }
    }

    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }

    pub fn pending(mut self, label: impl Into<SharedString>) -> Self {
        self.pending = Some(label.into());
        self
    }

    pub fn success(mut self, label: impl Into<SharedString>) -> Self {
        self.success = Some(label.into());
        self
    }

    pub fn error(mut self, label: impl Into<SharedString>) -> Self {
        self.error = Some(label.into());
        self
    }
}

/// Dresses `button` for `state`. Pending and success keep it disabled at
/// full opacity.
pub fn feedback_button(button: Button, state: FeedbackState, labels: FeedbackLabels) -> Button {
    let FeedbackLabels {
        icon,
        idle,
        pending,
        success,
        error,
    } = labels;
    match state {
        FeedbackState::Idle => {
            let button = button.label(idle);
            match icon {
                Some(name) => button.icon(name),
                None => button,
            }
        }
        FeedbackState::Pending => button
            .loading(true)
            .busy(true)
            .label(pending.unwrap_or(idle)),
        FeedbackState::Success => button
            .busy(true)
            .icon("check")
            .label(success.unwrap_or(idle)),
        FeedbackState::Error => button.icon("circle-alert").label(error.unwrap_or(idle)),
    }
}
