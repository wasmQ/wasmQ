use ratatui::text::{Line, Span};

/// Breaks `line` into rows of at most `width` columns, so that scrolling can
/// count them
pub fn wrap(line: Line<'_>, width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut rows = vec![Line::default()];
    let mut used = 0;

    for span in &line.spans {
        let mut piece = String::new();

        for c in span.content.chars() {
            let columns = Span::raw(c.to_string()).width();

            if used > 0 && used + columns > width {
                let full = std::mem::take(&mut piece);
                if let Some(row) = rows.last_mut() {
                    row.push_span(Span::styled(full, span.style));
                }
                rows.push(Line::default());
                used = 0;
            }

            piece.push(c);
            used += columns;
        }

        if let Some(row) = rows.last_mut() {
            row.push_span(Span::styled(piece, span.style));
        }
    }

    // The style of the line applies to each of its rows
    rows.into_iter().map(|row| row.style(line.style)).collect()
}
