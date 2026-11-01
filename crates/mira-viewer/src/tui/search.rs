//! Literal smart-case search over rendered text. Consecutive nonempty rows
//! concatenate so soft wrapping does not hide a match; blank rows separate
//! blocks. Coordinates refer to the original UTF-8 text, not case-folded bytes.
use vim_navigation::Cursor;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Match {
    pub start: Cursor,
    pub end: Cursor,
}
#[derive(Default)]
pub(super) struct Search {
    pub query: String,
    pub backwards: bool,
    pub matches: Vec<Match>,
}
impl Search {
    pub fn rebuild(&mut self, lines: &[String]) {
        self.rebuild_limited(lines, usize::MAX);
    }
    pub fn rebuild_limited(&mut self, lines: &[String], limit: usize) {
        self.matches.clear();
        if self.query.is_empty() {
            return;
        }
        let sensitive = self.query.chars().any(char::is_uppercase);
        let fold = |s: &str| {
            if sensitive {
                s.to_owned()
            } else {
                s.to_lowercase()
            }
        };
        let query = fold(&self.query);
        let mut text = String::new();
        let mut starts = Vec::with_capacity(lines.len());
        for line in lines {
            starts.push(text.len());
            text.push_str(&fold(line));
            if line.is_empty() {
                text.push('\n');
            }
        }
        for (at, matched) in text.match_indices(&query).take(limit) {
            let first = starts
                .partition_point(|&start| start <= at)
                .saturating_sub(1);
            let last_byte = at + matched.len() - 1;
            let last = starts
                .partition_point(|&start| start <= last_byte)
                .saturating_sub(1);
            self.matches.push(Match {
                start: Cursor::new(
                    first,
                    original_byte(&lines[first], at - starts[first], sensitive, false),
                ),
                end: Cursor::new(
                    last,
                    original_byte(&lines[last], last_byte - starts[last], sensitive, true),
                ),
            });
        }
    }
    pub fn next(&self, cursor: Cursor, reverse: bool, count: usize) -> Option<(usize, Cursor)> {
        let total = self.matches.len();
        if total == 0 {
            return None;
        }
        let position = |c: Cursor| (c.line(), c.byte_column());
        let backwards = self.backwards ^ reverse;
        let start = if backwards {
            self.matches
                .iter()
                .rposition(|m| position(m.start) < position(cursor))
                .unwrap_or(total - 1)
        } else {
            self.matches
                .iter()
                .position(|m| position(m.start) > position(cursor))
                .unwrap_or(0)
        };
        let steps = count.saturating_sub(1) % total;
        let index = if backwards {
            (start + total - steps) % total
        } else {
            (start + steps) % total
        };
        Some((index, self.matches[index].start))
    }
}
fn original_byte(line: &str, folded_byte: usize, sensitive: bool, end: bool) -> usize {
    let mut offset = 0;
    for (i, ch) in line.char_indices() {
        offset += if sensitive {
            ch.len_utf8()
        } else {
            ch.to_lowercase().map(char::len_utf8).sum()
        };
        if offset > folded_byte {
            return if end { i + ch.len_utf8() } else { i };
        }
    }
    line.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_case_folding_wrapping_and_repetition_use_original_coordinates() {
        let lines = ["İstanbul 日本", "語 and 日本語", "", "日本語"].map(String::from);
        let mut search = Search {
            query: "日本語".into(),
            ..Search::default()
        };
        search.rebuild(&lines);
        assert_eq!(search.matches.len(), 3);
        let (_, first) = search.next(Cursor::default(), false, 1).unwrap();
        assert_eq!(first, Cursor::new(0, "İstanbul ".len()));
        assert_eq!(search.matches[0].end, Cursor::new(1, "語".len()));
        assert_eq!(search.next(first, false, 3).unwrap().1, first);
        assert_eq!(search.next(first, true, 1).unwrap().1.line(), 3);
        search.query = "istanbul".into();
        search.rebuild(&lines);
        assert!(search.matches.is_empty()); // Unicode lowercase is not accent stripping.
        search.query = "i\u{307}stanbul".into();
        search.rebuild(&lines);
        assert_eq!(search.matches[0].end.byte_column(), "İstanbul".len());
        search.query = "And".into();
        search.rebuild(&lines);
        assert!(search.matches.is_empty());
        search.query.clear();
        search.rebuild(&lines);
        assert!(search.next(first, false, 1).is_none());
    }
}
