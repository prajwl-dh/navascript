//! Shared NavaScript diagnostics — a dependency-free leaf apart from the
//! syntax types.
//!
//! Parser, type checker and driver all report through this one type, so the
//! diagnostics interface is the shared surface for every front-end consumer.

use std::fmt;

use std::collections::BTreeMap;

use navascript_ast::{FileId, Span};

/// Severity of a compiler diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Error => f.write_str("error"),
            Severity::Warning => f.write_str("warning"),
        }
    }
}

/// Maps byte offsets to 1-based line and column positions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(source: &str) -> Self {
        let mut starts = vec![0u32];
        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                starts.push((index + 1) as u32);
            }
        }
        Self { starts }
    }

    pub fn position(&self, offset: u32) -> (u32, u32) {
        let line = self.starts.partition_point(|start| *start <= offset) as u32;
        let column = offset - self.starts[(line - 1) as usize] + 1;
        (line, column)
    }

    /// The text of one line, without its newline.
    pub fn line_text<'a>(&self, source: &'a str, line: u32) -> &'a str {
        let index = (line as usize).saturating_sub(1);
        let Some(&start) = self.starts.get(index) else {
            return "";
        };
        let start = start as usize;
        let end = source[start..]
            .find('\n')
            .map_or(source.len(), |offset| start + offset);
        &source[start..end]
    }
}

/// A diagnostic with a source position derived from its span.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub line: u32,
    pub column: u32,
}

impl Diagnostic {
    pub fn new(
        severity: Severity,
        message: impl Into<String>,
        span: Span,
        lines: &LineIndex,
    ) -> Self {
        let (line, column) = lines.position(span.start);
        Self {
            severity,
            message: message.into(),
            span,
            line,
            column,
        }
    }

    pub fn error(message: impl Into<String>, span: Span, lines: &LineIndex) -> Self {
        Self::new(Severity::Error, message, span, lines)
    }
}

/// Deduplicated, source-ordered diagnostics.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Diagnostics {
    items: Vec<Diagnostic>,
}

impl Diagnostics {
    /// Sort by span, then severity, then message, and remove exact duplicates.
    pub fn new(mut items: Vec<Diagnostic>) -> Self {
        items.sort_by(|a, b| {
            a.span
                .start
                .cmp(&b.span.start)
                .then(rank(a.severity).cmp(&rank(b.severity)))
                .then(a.message.cmp(&b.message))
        });
        items.dedup_by(|a, b| {
            a.span == b.span && a.severity == b.severity && a.message == b.message
        });
        Self { items }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        self.items.iter()
    }

    /// Render each diagnostic with a source snippet and caret.
    pub fn render(&self, source: &str) -> String {
        let lines = LineIndex::new(source);
        let mut out = String::new();
        for diagnostic in &self.items {
            out.push_str(&format!(
                "<input>:{}:{}: {}: {}\n",
                diagnostic.line, diagnostic.column, diagnostic.severity, diagnostic.message
            ));
            out.push_str("  ");
            out.push_str(lines.line_text(source, diagnostic.line));
            out.push('\n');
            out.push_str("  ");
            out.push_str(&" ".repeat(diagnostic.column.saturating_sub(1) as usize));
            let width = diagnostic.span.len().max(1) as usize;
            out.push_str(&"^".repeat(width));
            out.push('\n');
        }
        out
    }
}

/// Maps concatenated-source byte offsets back to the originating file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceMap {
    files: BTreeMap<FileId, SourceFile>,
    ranges: Vec<(u32, u32, FileId)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    name: String,
    source: String,
    start: u32,
}

impl SourceMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a file that begins at `start` in the concatenated source.
    pub fn add(
        &mut self,
        id: FileId,
        name: impl Into<String>,
        source: impl Into<String>,
        start: u32,
    ) {
        let source = source.into();
        let end = start + source.len() as u32;
        self.ranges.push((start, end, id));
        self.files.insert(
            id,
            SourceFile {
                name: name.into(),
                source,
                start,
            },
        );
    }

    /// Look up the file containing a concatenated-source offset.
    pub fn file_at(&self, offset: u32) -> Option<&SourceFile> {
        self.ranges
            .iter()
            .find(|(start, end, _)| offset >= *start && offset < *end)
            .and_then(|(_, _, id)| self.files.get(id))
    }
}

impl Diagnostics {
    /// Render diagnostics against their originating files, falling back to
    /// `<input>` when a span has no registered file.
    pub fn render_with(&self, map: &SourceMap) -> String {
        let mut out = String::new();
        for diagnostic in &self.items {
            let Some(file) = map.file_at(diagnostic.span.start) else {
                out.push_str(&format!(
                    "<input>:{}:{}: {}: {}\n",
                    diagnostic.line, diagnostic.column, diagnostic.severity, diagnostic.message
                ));
                continue;
            };
            let lines = LineIndex::new(&file.source);
            let offset = diagnostic.span.start.saturating_sub(file.start);
            let (line, column) = lines.position(offset);
            out.push_str(&format!(
                "{}:{}:{}: {}: {}\n",
                file.name, line, column, diagnostic.severity, diagnostic.message
            ));
            out.push_str("  ");
            out.push_str(lines.line_text(&file.source, line));
            out.push('\n');
            out.push_str("  ");
            out.push_str(&" ".repeat(column.saturating_sub(1) as usize));
            let width = diagnostic.span.len().max(1) as usize;
            out.push_str(&"^".repeat(width));
            out.push('\n');
        }
        out
    }
}

fn rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
    }
}
