//! Source identities, immutable revisions and original-source locations.
mod conventions;
mod message;
pub use conventions::{NamingConvention, NamingConventions};
mod names;
pub use message::{CodeQuote, DiagnosticMessage, DiagnosticPart, DiagnosticType};
pub use names::Names;
use std::sync::Arc;

/// The stable CSS name of a declared custom property in a project-relative module.
pub fn scoped_property(file: &FileId, name: &str) -> String {
    let hash = file.0.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("{name}-xcss-{hash:016x}")
}

/// Convert JSX state keys when the project selects the kebab-case convention.
pub fn state_key(key: &str) -> String {
    let chars: Vec<_> = key.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase()
            && i > 0
            && (chars[i - 1].is_ascii_lowercase()
                || chars[i - 1].is_ascii_digit()
                || chars[i - 1].is_ascii_uppercase()
                    && chars.get(i + 1).is_some_and(char::is_ascii_lowercase))
        {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Attribute names must survive HTML's ASCII case folding and DOM name checks.
pub fn state_attribute(file: &FileId, label: &str) -> String {
    let safe = label
        .bytes()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
        && !label.starts_with("xcss-encoded-");
    let name = if safe {
        label.to_owned()
    } else {
        format!(
            "xcss-encoded-{}",
            label
                .as_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        )
    };
    format!("data-{}", scoped_property(file, &name))
}

/// CSS identifier serialization for editor insertion (CSSOM serialize an identifier).
pub fn escape_identifier(value: &str) -> String {
    let chars: Vec<_> = value.chars().collect();
    let mut result = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '\0' {
            result.push('\u{fffd}');
        } else if c.is_control() || c.is_ascii_digit() && (i == 0 || i == 1 && chars[0] == '-') {
            result.push_str(&format!("\\{:x} ", c as u32));
        } else if c.is_ascii_alphanumeric()
            || c == '_'
            || c == '-' && (chars.len() != 1)
            || !c.is_ascii()
        {
            result.push(c);
        } else {
            result.push('\\');
            result.push(c);
        }
    }
    result
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FileId(pub String);

impl FileId {
    pub fn is_global(&self) -> bool {
        let name = self.0.rsplit(['/', '\\']).next().unwrap_or_default();
        let name = name.to_ascii_lowercase();
        name.ends_with(".xcss") && name.contains(".global.")
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}
impl TextRange {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
    pub fn contains(self, offset: usize) -> bool {
        self.start <= offset && offset < self.end
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    Error,
    Warning,
    Information,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Location {
    pub file: FileId,
    pub range: TextRange,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: DiagnosticMessage,
    pub location: Location,
    pub related: Vec<Location>,
}
impl Diagnostic {
    pub fn error(
        code: &'static str,
        file: &FileId,
        range: TextRange,
        message: impl Into<DiagnosticMessage>,
    ) -> Self {
        Self {
            code,
            severity: Severity::Error,
            message: message.into(),
            location: Location {
                file: file.clone(),
                range,
            },
            related: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

#[derive(Clone, Debug)]
pub struct SourceFile {
    pub id: FileId,
    pub revision: u64,
    text: Arc<str>,
    lines: Arc<[usize]>,
}
impl SourceFile {
    pub fn new(id: FileId, revision: u64, text: impl Into<Arc<str>>) -> Self {
        let text = text.into();
        let lines = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect::<Vec<_>>()
            .into();
        Self {
            id,
            revision,
            text,
            lines,
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn byte_to_utf16(&self, offset: usize) -> Option<Position> {
        if offset > self.text.len() || !self.text.is_char_boundary(offset) {
            return None;
        }
        let line = self.lines.partition_point(|&start| start <= offset) - 1;
        Some(Position {
            line,
            character: self.text[self.lines[line]..offset].encode_utf16().count(),
        })
    }
    pub fn utf16_to_byte(&self, position: Position) -> Option<usize> {
        let start = *self.lines.get(position.line)?;
        let end = self
            .lines
            .get(position.line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let mut units = 0;
        for (i, c) in self.text[start..end].char_indices() {
            if units == position.character {
                return Some(start + i);
            }
            if c == '\n' {
                return None;
            }
            units += c.len_utf16();
        }
        (units == position.character).then_some(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_marker_can_precede_other_filename_segments() {
        for path in [
            "vars.global.xcss",
            "vars.global.gen.xcss",
            "src/vars.gen.global.extra.xcss",
            r"C:\project\VARS.GLOBAL.GEN.XCSS",
        ] {
            assert!(FileId(path.into()).is_global(), "{path}");
        }
        for path in [
            "vars.xcss",
            "vars.globalish.gen.xcss",
            "vars.global.gen.css",
            "vars.global.xcss.bak",
            "src.global.gen/vars.xcss",
            r"C:\project.global.gen\vars.xcss",
        ] {
            assert!(!FileId(path.into()).is_global(), "{path}");
        }
    }

    #[test]
    fn unicode_positions() {
        let file = SourceFile::new(FileId("a".into()), 1, "é😀\r\nx");
        for i in (0..=file.text().len()).filter(|&i| file.text().is_char_boundary(i)) {
            assert_eq!(file.utf16_to_byte(file.byte_to_utf16(i).unwrap()), Some(i));
        }
        assert_eq!(
            file.utf16_to_byte(Position {
                line: 0,
                character: 2
            }),
            None
        );
    }
}
