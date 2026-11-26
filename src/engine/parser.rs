mod boundary;
mod chunks;
mod hunks;
use error_stack::Report;
use smallvec::SmallVec;
use std::path::PathBuf;
pub(crate) const BEGIN_PATCH_MARKER: &str = "*** Begin Patch";
pub(crate) const END_PATCH_MARKER: &str = "*** End Patch";
pub(crate) const ADD_FILE_MARKER: &str = "*** Add File: ";
pub(crate) const DELETE_FILE_MARKER: &str = "*** Delete File: ";
pub(crate) const UPDATE_FILE_MARKER: &str = "*** Update File: ";
pub(crate) const MOVE_TO_MARKER: &str = "*** Move to: ";
pub(crate) const EOF_MARKER: &str = "*** End of File";
pub(crate) const CHANGE_CONTEXT_MARKER: &str = "@@ ";
pub(crate) const EMPTY_CHANGE_CONTEXT_MARKER: &str = "@@";
type ParseResult<T> = Result<T, Report<ParseFailure>>;
pub(crate) fn parse_patch(patch: &str) -> ParseResult<Vec<FileHunk>> {
    boundary::parse_patch_lines(patch)
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileHunk<Target = PathBuf> {
    Add {
        path: Target,
        contents: String,
    },
    Delete {
        path: Target,
    },
    Update {
        path: Target,
        move_path: Option<Target>,
        chunks: Vec<UpdateChunk>,
    },
}
impl<Target> FileHunk<Target> {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "Borrow non-Copy paths without cloning the patch buffers"
    )]
    pub(crate) const fn paths(&self) -> (&Target, Option<&Target>) {
        match self {
            Self::Add { path, contents: _ } | Self::Delete { path } => (path, None),
            Self::Update {
                path,
                move_path,
                chunks: _,
            } => (path, move_path.as_ref()),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateChunk {
    pub(crate) patch_line: Option<usize>,
    pub(crate) change_context: Option<String>,
    pub(crate) old_lines: ChunkLines,
    pub(crate) new_lines: ChunkLines,
    pub(crate) old_endings: ChunkEndings,
    pub(crate) new_endings: ChunkEndings,
    pub(crate) is_end_of_file: bool,
}
pub(crate) type ChunkLines = SmallVec<[String; 4]>;
pub(crate) type ChunkEndings = SmallVec<[EndingSource; 4]>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndingSource {
    Input(Option<crate::text::Sequence>),
    Original {
        line: usize,
        input: Option<crate::text::Sequence>,
    },
}
pub(crate) fn search_lines(lines: &[String], endings: &[EndingSource]) -> ChunkLines {
    assert_eq!(
        lines.len(),
        endings.len(),
        "each patch line must have an ending source"
    );
    lines
        .iter()
        .zip(endings)
        .map(|(content, source)| {
            let sequence = match *source {
                EndingSource::Input(sequence)
                | EndingSource::Original {
                    input: sequence,
                    line: _,
                } => sequence,
            };
            format!(
                "{content}{}",
                sequence.map_or("", crate::text::Sequence::as_str)
            )
        })
        .collect()
}
#[derive(Debug, Clone, PartialEq, Eq, thiserror :: Error)]
pub(crate) enum ParseFailure {
    #[error("Invalid patch: {0}")]
    Patch(&'static str),
    #[error("Invalid patch hunk on line {line_number}: {message}")]
    Hunk {
        line_number: usize,
        message: &'static str,
    },
    #[error("Invalid patch hunk on line {line_number}: invalid path")]
    Path { line_number: usize },
}
impl ParseFailure {
    #[must_use]
    pub(crate) const fn hunk(line_number: usize, message: &'static str) -> Self {
        Self::Hunk {
            line_number,
            message,
        }
    }
}
