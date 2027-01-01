use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use serde_json::Value;

/// Pretty printed JSON with syntax highlighting
pub fn json(value: &Value) -> Vec<Line<'static>> {
    format!("{value:#}").lines().map(highlight).collect()
}

/// A line of pretty printed JSON, where strings never span lines
fn highlight(line: &str) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut rest = line;

    while let Some(first) = rest.chars().next() {
        let length = match first {
            '"' => string_length(rest),
            '{' | '}' | '[' | ']' | ',' | ':' | ' ' => 1,
            _ => rest.find([',', ' ', '}', ']']).unwrap_or(rest.len()),
        };
        let (token, tail) = rest.split_at(length);
        let token = token.to_string();

        spans.push(match first {
            '"' if tail.starts_with(':') => token.cyan(),
            '"' => token.green(),
            '-' | '0'..='9' => token.yellow(),
            't' | 'f' | 'n' => token.magenta(),
            _ => token.into(),
        });
        rest = tail;
    }

    Line::from(spans)
}

/// Bytes of the string `text` starts with, including its quotes
fn string_length(text: &str) -> usize {
    let mut escaped = false;

    for (index, c) in text.char_indices().skip(1) {
        match c {
            '"' if !escaped => return index + 1,
            '\\' => escaped = !escaped,
            _ => escaped = false,
        }
    }

    text.len()
}

#[cfg(test)]
mod tests {
    use ratatui::style::Color;
    use serde_json::json;

    #[test]
    fn colors_tokens_by_kind() {
        let lines = super::json(&json!({ "a\"b": ["x: y", -1.5, true, null] }));
        let colored: Vec<_> = lines
            .iter()
            .flat_map(|line| &line.spans)
            .filter_map(|span| Some((span.content.as_ref(), span.style.fg?)))
            .collect();

        assert_eq!(
            colored,
            [
                (r#""a\"b""#, Color::Cyan),
                (r#""x: y""#, Color::Green),
                ("-1.5", Color::Yellow),
                ("true", Color::Magenta),
                ("null", Color::Magenta),
            ]
        );
    }
}
