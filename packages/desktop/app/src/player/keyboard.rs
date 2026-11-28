//! The player's keyboard shortcuts (`video-keyboard.ts`).

use gpui_kit::Keystroke;

const SEEK_SECONDS: f64 = 5.;
const LONG_SEEK_SECONDS: f64 = 10.;
const VOLUME_STEP: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyCommand {
    TogglePlay,
    SeekBy(f64),
    /// `f64::INFINITY` seeks to the end.
    SeekTo(f64),
    /// A fraction of the timeline.
    SeekPercent(f64),
    VolumeBy(f32),
    ToggleMute,
    ToggleFullscreen,
}

/// The command `keystroke` maps to (`handleVideoKeyCommand`). Left and Right
/// seek only with `horizontal_seek`; shortcuts with Alt, Ctrl, or the
/// platform key belong to someone else.
pub fn command(keystroke: &Keystroke, horizontal_seek: bool) -> Option<KeyCommand> {
    let modifiers = &keystroke.modifiers;
    if modifiers.alt || modifiers.control || modifiers.platform {
        return None;
    }
    let key = keystroke.key.to_ascii_lowercase();
    Some(match key.as_str() {
        "space" | "k" => KeyCommand::TogglePlay,
        "left" if horizontal_seek => KeyCommand::SeekBy(-SEEK_SECONDS),
        "right" if horizontal_seek => KeyCommand::SeekBy(SEEK_SECONDS),
        "j" => KeyCommand::SeekBy(-LONG_SEEK_SECONDS),
        "l" => KeyCommand::SeekBy(LONG_SEEK_SECONDS),
        "up" => KeyCommand::VolumeBy(VOLUME_STEP),
        "down" => KeyCommand::VolumeBy(-VOLUME_STEP),
        "home" => KeyCommand::SeekTo(0.),
        "end" => KeyCommand::SeekTo(f64::INFINITY),
        "m" => KeyCommand::ToggleMute,
        "f" => KeyCommand::ToggleFullscreen,
        digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
            KeyCommand::SeekPercent(f64::from(digit.as_bytes()[0] - b'0') / 10.)
        }
        _ => return None,
    })
}
