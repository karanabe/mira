//! Keep short columns at their natural widths and share the remaining
//! terminal cells between longer columns before falling back to labels.
use super::{Builder, LayoutError, TablePolicy, Theme, Wrap, inlines, run, wrap};
use crate::sanitize_terminal_text;
use markdown_model::{Alignment, Table, plain_text};
use unicode_width::UnicodeWidthStr;

fn column_widths(table: &Table, available: usize, theme: &Theme) -> Option<Vec<usize>> {
    let mut widths = vec![1; table.header().cells().len()];
    let mut remaining = available.checked_sub(widths.len().saturating_sub(1) * 3)?;
    if remaining < widths.len() {
        return None;
    }
    for row in std::iter::once(table.header()).chain(table.rows()) {
        for (width, cell) in widths.iter_mut().zip(row.cells()) {
            // Includes generated labels for images and empty links.
            let rendered = inlines(cell.inlines(), theme.text, theme, None);
            let cells = rendered
                .iter()
                .map(|r| sanitize_terminal_text(&r.text).width())
                .sum();
            *width = (*width).max(cells);
        }
    }
    let mut order: Vec<_> = (0..widths.len()).collect();
    order.sort_unstable_by_key(|&index| widths[index]);
    for (i, index) in order.into_iter().enumerate() {
        let share = remaining / (widths.len() - i);
        let natural = widths[index];
        // Very narrow or excessively tall cells are easier to read stacked.
        if natural > share && (share < 10 || natural > 4 * share) {
            return None;
        }
        widths[index] = natural.min(share);
        remaining -= widths[index];
    }
    Some(widths)
}

impl Builder<'_> {
    pub(super) fn table(&mut self, table: &Table, prefix: &str) -> Result<(), LayoutError> {
        let theme = &self.options.theme;
        let available = usize::from(self.layout.width) - prefix.width();
        if self.options.tables == TablePolicy::Stacked {
            return self.stacked(table, prefix);
        }
        let Some(widths) = column_widths(table, available, theme) else {
            return self.stacked(table, prefix);
        };

        for (index, row) in std::iter::once(table.header())
            .chain(table.rows())
            .enumerate()
        {
            let style = if index == 0 {
                theme.heading
            } else {
                theme.text
            };
            let limit = self.options.line_limit;
            let remaining = limit.get() - self.layout.line_count();
            let mut columns = Vec::with_capacity(widths.len());
            let mut height = 1;
            for (cell, &width) in row.cells().iter().zip(&widths) {
                let mut lines = Vec::new();
                let runs = inlines(cell.inlines(), style, theme, None);
                wrap::lines(runs, width, Wrap::Prose, |line| {
                    if lines.len() >= remaining {
                        return Err(LayoutError::TooManyLines { limit });
                    }
                    lines.push(line);
                    Ok(())
                })?;
                height = height.max(lines.len());
                columns.push(lines.into_iter());
            }
            for _ in 0..height {
                let mut runs = vec![run(prefix, theme.muted)];
                for (i, (column, &width)) in columns.iter_mut().zip(&widths).enumerate() {
                    if i > 0 {
                        runs.push(run(" │ ", theme.muted));
                    }
                    let content = column.next().unwrap_or_default();
                    let pad = width.saturating_sub(wrap::width(&content));
                    let left = match table.alignments().get(i) {
                        Some(Alignment::Right) => pad,
                        Some(Alignment::Center) => pad / 2,
                        _ => 0,
                    };
                    if left > 0 {
                        runs.push(run(" ".repeat(left), theme.text));
                    }
                    runs.extend(content);
                    if left < pad && i + 1 < widths.len() {
                        runs.push(run(" ".repeat(pad - left), theme.text));
                    }
                }
                self.push(runs)?;
            }
            if index == 0 {
                let rule = widths
                    .iter()
                    .map(|w| "─".repeat(*w))
                    .collect::<Vec<_>>()
                    .join("─┼─");
                self.push(vec![run(prefix, theme.muted), run(rule, theme.muted)])?;
            }
        }
        Ok(())
    }

    fn stacked(&mut self, table: &Table, prefix: &str) -> Result<(), LayoutError> {
        let theme = &self.options.theme;
        let available = usize::from(self.layout.width) - prefix.width();
        let header = table.header().cells();
        // Retain header links and tables without any body rows.
        let mut titles = Vec::new();
        for (i, cell) in header.iter().enumerate() {
            if i > 0 {
                titles.push(run(" / ", theme.muted));
            }
            titles.extend(inlines(cell.inlines(), theme.heading, theme, None));
        }
        self.text(titles, prefix)?;
        for row in table.rows() {
            self.gap(prefix)?;
            for (i, cell) in row.cells().iter().enumerate() {
                let label = header
                    .get(i)
                    .map_or_else(|| format!("Column {}", i + 1), |c| plain_text(c.inlines()));
                let label = sanitize_terminal_text(&label);
                let marker = run(format!("{label}: "), theme.heading);
                let mut value = inlines(cell.inlines(), theme.text, theme, None);
                if marker.text.width() <= available / 3 {
                    self.hanging(value, prefix, marker)?;
                } else {
                    value.insert(0, marker);
                    self.text(value, prefix)?;
                }
            }
        }
        Ok(())
    }
}
