/// A conservative destination category for an untrusted Markdown target.
///
/// Classification grants no authority and performs no navigation. The caller
/// remains responsible for filesystem containment and explicit user intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    /// A relative path or an in-document fragment; still needs root containment checks.
    Local,
    /// An explicit HTTP, HTTPS or mailto URL; open only on user action.
    External,
    /// An unsafe, absolute, ambiguous or unsupported destination.
    Blocked,
}

/// Classifies a destination using an explicit scheme allowlist.
///
/// Percent escapes are decoded for policy checks as well as inspecting literal
/// characters. `http`, `https`, and `mailto` are [`TargetKind::External`]. A
/// target without a scheme or absolute-path prefix is [`TargetKind::Local`].
/// Invalid UTF-8 escapes, encoded schemes, control characters, backslashes,
/// surrounding whitespace, absolute paths, and every other scheme are
/// [`TargetKind::Blocked`].
///
/// This function does not fully validate URLs, normalize filesystem paths, or
/// prove root containment. It performs no network or filesystem operation.
pub fn classify_target(target: &str) -> TargetKind {
    let Ok(decoded) = percent_encoding::percent_decode_str(target).decode_utf8() else {
        return TargetKind::Blocked;
    };
    if decoded.chars().any(|c| c.is_control() || c == '\\')
        || decoded.starts_with('/')
        || decoded.trim() != decoded
    {
        return TargetKind::Blocked;
    }
    let prefix = decoded.split(['/', '#', '?']).next().unwrap_or_default();
    if let Some((scheme, _)) = prefix.split_once(':') {
        // Encoded schemes must never change meaning when passed to a browser.
        if !target.starts_with(&format!("{scheme}:")) {
            return TargetKind::Blocked;
        }
        if ["http", "https", "mailto"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
        {
            TargetKind::External
        } else {
            TargetKind::Blocked
        }
    } else {
        TargetKind::Local
    }
}

/// Returns text with Rust control characters removed for terminal display.
///
/// Line feeds are preserved and tabs expand to four ASCII spaces. This removes
/// characters such as ESC, DEL, and C1 controls, so the function itself never
/// emits an ANSI or OSC sequence. It does not wrap text, escape shell syntax,
/// or normalize Unicode formatting characters.
pub fn terminal_text(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => safe.push_str("    "),
            '\n' => safe.push(c),
            c if c.is_control() => {}
            c => safe.push(c),
        }
    }
    safe
}
