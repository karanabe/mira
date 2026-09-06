use crate::Layout;
use ratatui_core::{buffer::Buffer, layout::Rect, text::Span, widgets::StatefulWidget};
use unicode_width::UnicodeWidthStr;

/// Caller-owned scrolling and link-selection state.
///
/// The widget mutates only [`ViewState::scroll`] to clamp it during rendering.
/// Key bindings, selection movement, and link activation belong to the host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewState {
    /// Zero-based top row in the prepared document.
    pub scroll: usize,
    /// Selected [`mira_markdown::Document::links`] index.
    ///
    /// Selection changes styling only. Opening a destination is always the
    /// caller's explicit action. An ID absent from the layout selects nothing.
    pub selected_link: Option<usize>,
}
impl ViewState {
    /// Clamps a retained scroll offset to the last full viewport.
    ///
    /// Call this after changing documents or content-area height. If the
    /// document is shorter than `height`, `scroll` becomes zero. A zero height
    /// permits the offset to reach [`Layout::line_count`]. Rendering calls this
    /// method automatically when the buffer intersection is non-empty.
    pub fn clamp(&mut self, layout: &Layout, height: u16) {
        self.scroll = self
            .scroll
            .min(layout.line_count().saturating_sub(usize::from(height)));
    }
    /// Moves the viewport just enough to reveal a document-relative row.
    ///
    /// Rows above the viewport become its first row. Rows below it become its
    /// last row. With zero height, `scroll` becomes `row`. Call [`ViewState::clamp`]
    /// afterward if `row` might exceed the current layout.
    pub fn reveal(&mut self, row: usize, height: u16) {
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll.saturating_add(usize::from(height)) {
            self.scroll = row.saturating_sub(usize::from(height).saturating_sub(1));
        }
    }
}
/// A borrowed, already-wrapped Markdown widget.
///
/// Create one with [`Layout::widget`]. Rendering intersects the supplied area
/// with the buffer, clamps scroll state, and clips rows and columns to that
/// intersection. A smaller area does not rewrap text; prepare a layout for the
/// new content width after a resize.
#[derive(Clone, Copy, Debug)]
pub struct MarkdownWidget<'a> {
    pub(crate) layout: &'a Layout,
}
impl StatefulWidget for MarkdownWidget<'_> {
    type State = ViewState;
    fn render(self, area: Rect, buf: &mut Buffer, state: &mut Self::State) {
        let area = area.intersection(buf.area);
        if area.is_empty() {
            return;
        }
        state.clamp(self.layout, area.height);
        for (offset, line) in self
            .layout
            .lines
            .iter()
            .skip(state.scroll)
            .take(usize::from(area.height))
            .enumerate()
        {
            let mut x = area.x;
            for run in line {
                if x >= area.right() {
                    break;
                }
                let style = if run.link.is_some() && run.link == state.selected_link {
                    run.style.patch(self.layout.selected)
                } else {
                    run.style
                };
                buf.set_span(
                    x,
                    area.y + offset as u16,
                    &Span::styled(&run.text, style),
                    area.right() - x,
                );
                x = x.saturating_add(run.text.width().min(usize::from(u16::MAX)) as u16);
            }
        }
    }
}
