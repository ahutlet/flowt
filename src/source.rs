//! Source files and positions in them.

use std::ops::Range;

/// Which file a span is in: the program, another file, or a part of the library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(pub u32);

/// A piece of source code, as byte offsets into one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub file: FileId,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn to(self, last: Span) -> Span {
        Span {
            end: last.end,
            ..self
        }
    }

    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

pub struct SourceFile {
    /// The path as the person typed it, or the name of a part of the library.
    pub path: String,
    pub text: String,
    /// Only the library can have functions that are written in C.
    pub is_library: bool,
    /// The byte offset where each line starts.
    lines: Vec<usize>,
}

/// A span seen as a person sees it. Lines and columns start at 1, and columns
/// count characters.
pub struct Place<'a> {
    pub path: &'a str,
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub line_text: &'a str,
}

impl SourceFile {
    pub fn new(path: String, text: String) -> SourceFile {
        let after_breaks = text.match_indices('\n').map(|(at, _)| at + 1);
        let lines = std::iter::once(0).chain(after_breaks).collect();
        SourceFile {
            path,
            text,
            is_library: false,
            lines,
        }
    }

    fn line(&self, offset: usize) -> usize {
        self.lines.partition_point(|&start| start <= offset)
    }
}

#[derive(Default)]
pub struct Sources {
    files: Vec<SourceFile>,
}

impl Sources {
    pub fn add(&mut self, file: SourceFile) -> FileId {
        self.files.push(file);
        FileId(self.files.len() as u32 - 1)
    }

    /// Every file, in the order in which they were read.
    pub fn ids(&self) -> impl Iterator<Item = FileId> + use<> {
        (0..self.files.len() as u32).map(FileId)
    }

    pub fn file(&self, id: FileId) -> &SourceFile {
        &self.files[id.0 as usize]
    }

    pub fn text(&self, span: Span) -> &str {
        &self.file(span.file).text[span.range()]
    }

    pub fn line(&self, span: Span) -> usize {
        self.file(span.file).line(span.start as usize)
    }

    pub fn place(&self, span: Span) -> Place<'_> {
        let file = self.file(span.file);
        let Range { start, end } = span.range();
        let line = file.line(start);
        let line_start = file.lines[line - 1];
        let line_text = file.text[line_start..].lines().next().unwrap_or("");
        let end = end.min(line_start + line_text.len()).max(start);
        Place {
            path: &file.path,
            line,
            column: file.text[line_start..start].chars().count() + 1,
            length: file.text[start..end].chars().count().max(1),
            line_text,
        }
    }
}
