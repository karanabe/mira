//! Terminal key adapter. Motion counts and cursor/viewport semantics are owned
//! by vim-navigation; panel changes and application commands remain in the TUI.
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use vim_navigation::{Motion, MotionKind as M, MotionResolution, MotionState};

#[derive(Default)]
pub(super) struct Navigation {
    commands: MotionState,
    prefix: Option<char>,
}
impl Navigation {
    pub fn reset(&mut self) {
        self.commands.reset_pending();
        self.prefix = None;
    }
    pub fn awaiting_target(&self) -> bool {
        self.commands.is_awaiting_target()
    }
    pub fn count(&mut self) -> usize {
        self.commands.take_count().unwrap_or(1)
    }
    // Some(None) consumes a prefix; None leaves the key to the application.
    pub fn key(&mut self, key: KeyEvent) -> Option<Option<Motion>> {
        if key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            self.reset();
            return None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.awaiting_target() {
            if !ctrl && let KeyCode::Char(c) = key.code {
                return Some(self.commands.accept_target(c));
            }
            self.reset();
            return Some(None);
        }
        let kind = if ctrl {
            self.prefix = None;
            match key.code {
                KeyCode::Char('p') => M::Up,
                KeyCode::Char('d') => M::HalfPageDown,
                KeyCode::Char('u') => M::HalfPageUp,
                KeyCode::Char('f') => M::PageDown,
                KeyCode::Char('b') => M::PageUp,
                KeyCode::Char('e') => M::ScrollLineDown,
                KeyCode::Char('y') => M::ScrollLineUp,
                KeyCode::Home => M::BufferTop,
                KeyCode::End => M::BufferBottom,
                _ => {
                    self.reset();
                    return None;
                }
            }
        } else {
            if let Some(prefix) = self.prefix.take() {
                match (prefix, key.code) {
                    ('g', KeyCode::Char('g')) => M::BufferTop,
                    ('g', KeyCode::Char('e')) => M::WordEndBackward,
                    ('g', KeyCode::Char('E')) => M::BigWordEndBackward,
                    ('z', KeyCode::Char('z')) => M::CursorToWindowMiddle,
                    ('z', KeyCode::Char('t')) => M::CursorToWindowTop,
                    ('z', KeyCode::Char('b')) => M::CursorToWindowBottom,
                    _ => {
                        self.reset();
                        return Some(None);
                    }
                }
            } else {
                if let KeyCode::Char(c) = key.code {
                    if self.commands.push_count_digit(c) {
                        return Some(None);
                    }
                    if matches!(c, 'g' | 'z') {
                        self.prefix = Some(c);
                        return Some(None);
                    }
                }
                match key.code {
                    KeyCode::Char('h') | KeyCode::Left => M::Left,
                    KeyCode::Char('j') | KeyCode::Down => M::Down,
                    KeyCode::Char('k') | KeyCode::Up => M::Up,
                    KeyCode::Char('l') | KeyCode::Right => M::Right,
                    KeyCode::Char('w') => M::WordForward,
                    KeyCode::Char('W') => M::BigWordForward,
                    KeyCode::Char('b') => M::WordBackward,
                    KeyCode::Char('B') => M::BigWordBackward,
                    KeyCode::Char('e') => M::WordEndForward,
                    KeyCode::Char('E') => M::BigWordEndForward,
                    KeyCode::Char('0') | KeyCode::Home => M::LineStart,
                    KeyCode::Char('^') => M::FirstNonBlank,
                    KeyCode::Char('$') | KeyCode::End => M::LineEnd,
                    KeyCode::Char('G') => M::BufferBottom,
                    KeyCode::Char('H') => M::WindowTop,
                    KeyCode::Char('M') => M::WindowMiddle,
                    KeyCode::Char('L') => M::WindowBottom,
                    KeyCode::Char('{') => M::ParagraphBackward,
                    KeyCode::Char('}') => M::ParagraphForward,
                    KeyCode::Char('%') => M::MatchingPair,
                    KeyCode::Char('f') => M::FindForward,
                    KeyCode::Char('F') => M::FindBackward,
                    KeyCode::Char('t') => M::TillForward,
                    KeyCode::Char('T') => M::TillBackward,
                    KeyCode::Char(';') => M::RepeatCharacterSearch,
                    KeyCode::Char(',') => M::ReverseCharacterSearch,
                    KeyCode::PageDown => M::PageDown,
                    KeyCode::PageUp => M::PageUp,
                    _ => {
                        self.reset();
                        return None;
                    }
                }
            }
        };
        Some(match self.commands.finish(Motion::new(kind)) {
            MotionResolution::Ready(motion) => Some(motion),
            _ => None,
        })
    }
}
