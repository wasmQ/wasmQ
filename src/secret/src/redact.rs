//! Removes secret values from text before it's stored or printed.
//!
//! Only matches a value as is, or escaped as a JSON or Rust string. A task which
//! transforms a secret in any other way gets it past this.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::sync::{LazyLock, RwLock};

use serde_json::Value;

const REDACTED: &str = "[REDACTED]";

/// Values resolved by this process. They're never forgotten, as dependencies may
/// log after the job which used them is done.
static LOGGED: LazyLock<RwLock<Redactor>> = LazyLock::new(Default::default);

#[derive(Clone, Default)]
pub struct Redactor {
    patterns: BTreeSet<String>,
}

impl Redactor {
    pub fn new(values: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut patterns = BTreeSet::new();

        for value in values {
            let mut forms = vec![value.as_ref().to_string()];

            // Twice, as a serialized text may be serialized again
            for _ in 0..2 {
                let escaped: Vec<_> = forms
                    .iter()
                    .flat_map(|form| [json_escape(form), debug_escape(form)])
                    .collect();
                forms.extend(escaped);
            }

            patterns.extend(forms.into_iter().filter(|form| !form.is_empty()));
        }

        Self { patterns }
    }

    pub fn text(&self, text: &str) -> String {
        // Every match is found before replacing any, as secrets may overlap
        let mut matches: Vec<(usize, usize)> = Vec::new();

        for pattern in &self.patterns {
            let mut from = 0;

            while let Some(found) = text[from..].find(pattern.as_str()) {
                let start = from + found;
                matches.push((start, start + pattern.len()));
                from = start + text[start..].chars().next().map_or(1, char::len_utf8);
            }
        }

        matches.sort_unstable();

        let mut output = String::with_capacity(text.len());
        let mut end = 0;

        for (start, match_end) in matches {
            // An overlapping match only extends the one already replaced
            if start >= end {
                output.push_str(&text[end..start]);
                output.push_str(REDACTED);
            }
            end = end.max(match_end);
        }

        output.push_str(&text[end..]);
        output
    }

    /// Redacts text which may end in the middle of a value, by also dropping
    /// as much of the end as an incomplete value could take
    pub fn partial_text(&self, text: &str) -> String {
        let mut output = self.text(text);
        let longest = self.patterns.iter().map(String::len).max().unwrap_or(0);
        let mut end = output.len().saturating_sub(longest.saturating_sub(1));

        while !output.is_char_boundary(end) {
            end -= 1;
        }

        output.truncate(end);
        output
    }

    /// Redacts strings, object keys and numbers
    pub fn value(&self, value: Value) -> Value {
        if self.patterns.is_empty() {
            return value;
        }

        match value {
            Value::String(string) => Value::String(self.text(&string)),
            Value::Number(number) => {
                let text = number.to_string();
                let redacted = self.text(&text);

                if redacted == text {
                    Value::Number(number)
                } else {
                    Value::String(redacted)
                }
            }
            Value::Array(items) => items.into_iter().map(|item| self.value(item)).collect(),
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .map(|(key, item)| (self.text(&key), self.value(item)))
                    .collect(),
            ),
            other => other,
        }
    }
}

fn json_escape(value: &str) -> String {
    let quoted = Value::from(value).to_string();
    quoted[1..quoted.len() - 1].to_string()
}

fn debug_escape(value: &str) -> String {
    let quoted = format!("{value:?}");
    quoted[1..quoted.len() - 1].to_string()
}

/// Redacts the values of `redactor` from every later log line
pub fn remember_for_logs(redactor: &Redactor) {
    if let Ok(mut logged) = LOGGED.write() {
        logged.patterns.extend(redactor.patterns.iter().cloned());
    }
}

pub fn redact_line(line: &str) -> String {
    match LOGGED.read() {
        Ok(logged) => logged.text(line),
        // Better to lose a line than to print a secret
        Err(_) => format!("{REDACTED}\n"),
    }
}

/// Log writer for `tracing_subscriber`, which passes each event in a single write
pub struct RedactingWriter<W>(pub W);

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let line = redact_line(&String::from_utf8_lossy(buf));
        self.0.write_all(line.as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn redacts_overlapping_and_escaped_values() {
        let redactor = Redactor::new(["abcd", "cdef", "pa\"ss\nword", "aa"]);

        assert_eq!(redactor.text("x abcdef y"), "x [REDACTED] y");
        assert_eq!(redactor.text("aaa"), "[REDACTED]");
        assert_eq!(redactor.text("abcdabcd"), "[REDACTED][REDACTED]");

        let json = json!({ "key": "pa\"ss\nword" }).to_string();
        assert_eq!(redactor.text(&json), r#"{"key":"[REDACTED]"}"#);
        let debug = format!("{:?}", "pa\"ss\nword");
        assert_eq!(redactor.text(&debug), "\"[REDACTED]\"");
    }

    #[test]
    fn withholds_an_incomplete_value() {
        let redactor = Redactor::new(["secret"]);

        assert_eq!(
            redactor.partial_text("a secret, then secr"),
            "a [REDACTED], then"
        );
        assert_eq!(Redactor::default().partial_text("abc"), "abc");
    }

    #[test]
    fn redacts_keys_and_numbers() {
        let redactor = Redactor::new(["1234"]);
        let value = json!({ "1234": [912345, 5, true] });

        assert_eq!(
            redactor.value(value),
            json!({ "[REDACTED]": ["9[REDACTED]5", 5, true] })
        );
    }
}
