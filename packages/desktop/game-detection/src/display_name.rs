use crate::matcher::CandidateGameMatch;

#[derive(Clone, Copy)]
pub struct ProcessDisplayName<'a> {
    /// OS-supplied product/description name (for example Windows version info).
    pub product_name: Option<&'a str>,
    pub preferred: Option<&'a str>,
    pub title: Option<&'a str>,
    pub executable: Option<&'a str>,
    pub fallback: Option<&'a str>,
}

/// The catalog's or the user's name for a detected game. Executable metadata
/// identifies the capture target and may carry implementation labels such as
/// "League of Legends (TM) Client" instead of the catalog name.
pub fn readable_detected_game_name(candidate: &CandidateGameMatch) -> String {
    clean_user_facing_process_name(&candidate.name).unwrap_or_else(|| candidate.name.clone())
}

pub fn user_facing_process_name(input: ProcessDisplayName<'_>) -> Option<String> {
    if let Some(name) = input.product_name.and_then(clean_user_facing_process_name) {
        return Some(name);
    }

    if let Some(preferred) = input.preferred.and_then(clean_user_facing_process_name)
        && !compact_process_name_needs_spacing(&preferred)
    {
        return Some(preferred);
    }

    input
        .preferred
        .and_then(humanize_compact_process_name)
        .or_else(|| input.title.and_then(humanize_compact_process_name))
        .or_else(|| input.executable.and_then(humanize_compact_process_name))
        .or_else(|| input.fallback.and_then(humanize_compact_process_name))
}

pub fn clean_user_facing_process_name(value: &str) -> Option<String> {
    let name = value.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn compact_process_name_needs_spacing(value: &str) -> bool {
    clean_user_facing_process_name(value)
        .as_deref()
        .is_some_and(compact_process_name_token_needs_spacing)
}

fn compact_process_name_token_needs_spacing(value: &str) -> bool {
    let mut previous = None;
    let mut chars = value.chars().peekable();

    while let Some(ch) = chars.next() {
        if matches!(ch, '.' | '_' | '\\' | '/') {
            return true;
        }

        if let Some(previous) = previous
            && compact_name_boundary(previous, ch, chars.peek().copied())
        {
            return true;
        }
        previous = Some(ch);
    }

    false
}

fn humanize_compact_process_name(value: &str) -> Option<String> {
    let stem = value
        .strip_suffix(".exe")
        .or_else(|| value.strip_suffix(".EXE"))
        .unwrap_or(value)
        .trim();
    if stem.is_empty() {
        return None;
    }

    let compact = stem.replace(['\\', '/', '_', '.'], " ");
    let name = compact
        .split_whitespace()
        .map(humanize_compact_word)
        .collect::<Vec<_>>()
        .join(" ");
    clean_user_facing_process_name(&name)
}

fn humanize_compact_word(value: &str) -> String {
    let mut result = String::new();
    let mut previous = None;
    let mut chars = value.chars().peekable();

    while let Some(ch) = chars.next() {
        if let Some(previous) = previous
            && compact_name_boundary(previous, ch, chars.peek().copied())
        {
            result.push(' ');
        }
        result.push(ch);
        previous = Some(ch);
    }

    result
}

fn compact_name_boundary(previous: char, current: char, next: Option<char>) -> bool {
    if current.is_ascii_digit() && previous.is_ascii_alphabetic() {
        return true;
    }
    if current.is_ascii_alphabetic() && previous.is_ascii_digit() {
        return true;
    }
    if current.is_ascii_uppercase() && previous.is_ascii_lowercase() {
        return true;
    }
    current.is_ascii_uppercase()
        && previous.is_ascii_uppercase()
        && next.is_some_and(|next| next.is_ascii_lowercase())
}
