//! A conflict ready to be drawn.

use std::{ops::Range, path::Path, sync::Arc};

use gitatlas_core::vcs::git::{ConflictFile, ConflictKind, Merge, MergeSide, Versions};
use gpui_kit::{
    HighlightStyle,
    component::{Rope, highlighter::SyntaxHighlighter, input::HighlightStyleResolver},
};

/// What the list says about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    /// How many conflicts wait.
    Conflicts(usize),
    NotText,
    /// Only one of the sides has it.
    Missing,
    /// None of the sides has it.
    Gone,
}

impl Note {
    /// Reads what is needed for the list. `draft` is what was solved before.
    pub fn new(file: &ConflictFile, draft: Option<&str>) -> Self {
        match &file.kind {
            ConflictKind::Text(versions) => Self::Conflicts(start(versions, draft).pending()),
            ConflictKind::Missing(_) => Self::Missing,
            ConflictKind::Gone => Self::Gone,
            ConflictKind::NotText => Self::NotText,
        }
    }

    pub(super) fn text(self) -> String {
        match self {
            Self::Conflicts(0) => "resolvido".to_owned(),
            Self::Conflicts(count) => crate::text::count(count, "conflito", "conflitos"),
            Self::NotText => "binário".to_owned(),
            Self::Missing => "apagado em um lado".to_owned(),
            Self::Gone => "apagado nos dois lados".to_owned(),
        }
    }
}

/// The merge from the versions alone.
pub(super) fn fresh(versions: &Versions) -> Merge {
    Merge::new(&versions.base, &versions.current, &versions.incoming, false)
}

fn start(versions: &Versions, draft: Option<&str>) -> Merge {
    let mut merge = fresh(versions);
    merge.resume(draft.unwrap_or(&versions.text));
    merge
}

/// Making one takes time: do it in the background.
pub struct ConflictContent {
    pub(super) file: Arc<ConflictFile>,
    pub(super) body: Body,
}

pub(super) enum Body {
    Text(Box<Text>),
    /// This side deleted the file.
    Missing(MergeSide),
    Gone,
    /// The bytes that each side has.
    NotText {
        current: Option<u64>,
        incoming: Option<u64>,
    },
}

pub(super) struct Text {
    pub merge: Merge,
    /// The merge as the file has it. What differs is only here and in the draft.
    pub in_file: Merge,
    pub sides: Sides,
}

/// The lines of the base and of the two sides, with their colors.
pub(super) struct Sides {
    pub current: Lines,
    pub base: Lines,
    pub incoming: Lines,
}

impl ConflictContent {
    /// `size` tells how many bytes a side has.
    pub fn new(
        file: ConflictFile,
        draft: Option<&str>,
        size: impl Fn(MergeSide) -> Option<u64>,
    ) -> Self {
        let body = match &file.kind {
            ConflictKind::Text(versions) => {
                let lines = |text: &str| Lines::new(text, &file.path);
                Body::Text(Box::new(Text {
                    merge: start(versions, draft),
                    in_file: start(versions, None),
                    sides: Sides {
                        current: lines(&versions.current),
                        base: lines(&versions.base),
                        incoming: lines(&versions.incoming),
                    },
                }))
            }
            ConflictKind::Missing(side) => Body::Missing(*side),
            ConflictKind::Gone => Body::Gone,
            ConflictKind::NotText => Body::NotText {
                current: size(MergeSide::Current),
                incoming: size(MergeSide::Incoming),
            },
        };
        Self { file: Arc::new(file), body }
    }
}

/// A text that shows a few lines at a time.
pub(super) struct Lines {
    text: String,
    /// Where each line starts.
    starts: Vec<usize>,
    colors: SyntaxHighlighter,
    /// The characters of the longest line.
    pub width: usize,
}

impl Lines {
    fn new(text: &str, path: &Path) -> Self {
        let starts = [0].into_iter().chain(text.match_indices('\n').map(|(at, _)| at + 1));
        let mut colors = SyntaxHighlighter::new(language_of(path));
        colors.update(None, &Rope::from_str(text), None);
        let width =
            |line: &str| line.chars().map(|it| if it == '\t' { TAB.len() } else { 1 }).sum();
        Self {
            starts: starts.collect(),
            width: text.lines().map(width).max().unwrap_or_default(),
            text: text.to_owned(),
            colors,
        }
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// These lines and the colors of their parts.
    pub fn styled(&self, lines: Range<usize>, theme: &dyn HighlightStyleResolver) -> Vec<Styled> {
        let place = |line: usize| {
            let end = self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1);
            self.starts[line]..end
        };
        let lines = lines.start..lines.end.min(self.len());
        if lines.is_empty() {
            return Vec::new();
        }
        let all = place(lines.start).start..place(lines.end - 1).end;
        let styles = self.colors.styles(&all, theme);
        lines
            .map(|line| {
                let line = place(line);
                let inside = styles.iter().filter_map(|(range, style)| {
                    let (start, end) = (range.start.max(line.start), range.end.min(line.end));
                    (start < end).then(|| (start - line.start..end - line.start, *style))
                });
                expand(&self.text[line.clone()], inside.collect())
            })
            .collect()
    }
}

/// A line and the colors of its parts.
type Styled = (String, Vec<(Range<usize>, HighlightStyle)>);

const TAB: &str = "    ";

/// A tab has no width when it is drawn, so it becomes spaces.
fn expand(text: &str, styles: Vec<(Range<usize>, HighlightStyle)>) -> Styled {
    if !text.contains('\t') {
        return (text.to_owned(), styles);
    }
    let place = |at: usize| at + text[..at].matches('\t').count() * (TAB.len() - 1);
    let styles = styles.into_iter().map(|(it, style)| (place(it.start)..place(it.end), style));
    (text.replace('\t', TAB), styles.collect())
}

/// The language for the colors, by the name of the file.
pub(super) fn language_of(path: &Path) -> &'static str {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let extension = name.rsplit_once('.').map_or(&*name, |(_, extension)| extension);
    match extension {
        "rs" => "rust",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "json" | "jsonc" => "json",
        "html" | "htm" | "xml" | "svg" | "csproj" | "props" | "targets" => "html",
        "css" | "scss" => "css",
        "py" | "pyi" => "python",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hxx" => "cpp",
        "cs" => "csharp",
        "php" => "php",
        "rb" => "ruby",
        "lua" => "lua",
        "sh" | "bash" => "bash",
        "sql" => "sql",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "md" | "mdx" => "markdown",
        "makefile" | "gnumakefile" | "mk" => "make",
        _ => "text",
    }
}
