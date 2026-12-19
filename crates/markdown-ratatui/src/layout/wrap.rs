//! Wrap across inline style boundaries, keeping the original link and style
//! on each grapheme. Break opportunities are a property of the whole text.
use super::{LayoutError, Run};
use crate::sanitize_terminal_text;
use unicode_linebreak::linebreaks;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wrap {
    Prose,
    Literal,
    Clip,
}

pub(super) fn width(runs: &[Run]) -> usize {
    runs.iter().map(|r| r.text.width()).sum()
}

pub(super) fn lines(
    runs: Vec<Run>,
    width: usize,
    mode: Wrap,
    mut emit: impl FnMut(Vec<Run>) -> Result<(), LayoutError>,
) -> Result<(), LayoutError> {
    debug_assert!(width > 0);
    let mut text = String::new();
    let mut styles = Vec::with_capacity(runs.len());
    for run in runs {
        text.push_str(&sanitize_terminal_text(&run.text));
        styles.push((text.len(), run.style, run.link));
    }
    let mut styles = styles.into_iter().peekable();
    let mut breaks = linebreaks(&text);
    let mut next_break = 0;
    let mut line: Vec<Run> = Vec::new();
    let mut used = 0;
    for (at, mut grapheme) in text.grapheme_indices(true) {
        if grapheme == "\n" {
            emit(std::mem::take(&mut line))?;
            used = 0;
            continue;
        }
        if mode == Wrap::Prose && at >= next_break {
            // Only break between complete graphemes, even if the Unicode
            // line breaker and grapheme segmenter use different versions.
            next_break = breaks
                .find(|&(end, _)| end > at)
                .map_or(text.len(), |b| b.0);
            // Count spaces before a soft break. The search adapter joins
            // adjacent rows, so dropping them would fuse separate words.
            let word = text[at..next_break].trim_end_matches('\n');
            let cells = word.width();
            if used > 0 && cells <= width && used + cells > width {
                emit(std::mem::take(&mut line))?;
                used = 0;
            }
        }
        let mut cells = grapheme.width();
        if cells > width {
            grapheme = "�";
            cells = 1;
        }
        if used + cells > width {
            if mode == Wrap::Clip {
                // Clip the rest of the physical line, including narrower glyphs.
                used = width + 1;
                continue;
            }
            emit(std::mem::take(&mut line))?;
            used = 0;
        }
        while styles.peek().is_some_and(|&(end, _, _)| end <= at) {
            styles.next();
        }
        let &(_, style, link) = styles.peek().expect("each grapheme has a source run");
        if let Some(last) = line.last_mut()
            && last.style == style
            && last.link == link
        {
            last.text.push_str(grapheme);
        } else {
            line.push(Run {
                text: grapheme.to_owned(),
                style,
                link,
            });
        }
        used += cells;
    }
    emit(line)
}
