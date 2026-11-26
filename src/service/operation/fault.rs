use crate::{path_expansion::PathExpansionError, service::RuntimeError};
use core::fmt;
use error_stack::Report;
use std::{
    io,
    path::{Path, PathBuf},
};
pub(crate) type OperationResult<T> = Result<T, Report<OperationError>>;
#[derive(Debug, thiserror::Error)]
pub(crate) enum OperationError {
    #[error("patch must not be empty")]
    EmptyPatch,
    #[error("No files were modified.")]
    NoFiles,
    #[error("No effective file operations remained after merging.")]
    NoEffectiveChanges,
    #[error("Could not parse apply_patch request")]
    Parse,
    #[error("Failed to expand patch path")]
    ExpandPath,
    #[error("Requires an absolute path")]
    RelativeAdd,
    #[error("Requires an absolute path")]
    RelativeDelete,
    #[error("Patch path is empty")]
    EmptyPath,
    #[error(
        "Patch path must be absolute or relative to the process working directory without a drive or root prefix"
    )]
    RootedRelativePath,
    #[error("{action}: {problem}")]
    FileInput {
        action: &'static str,
        problem: FileProblem,
    },
    #[error("Relative patch requires a regular source file")]
    RelativeSourceType,
    #[error("Relative move destination already exists; use an absolute path to overwrite it")]
    OccupiedDestination,
    #[error(
        "A move with a relative path requires expected old lines or an @@ context in the source update"
    )]
    UnverifiedMove,
    #[error("Could not match update chunk")]
    Chunk,
    #[error("ids must not be empty")]
    EmptyUndo,
    #[error("invalid operation ID")]
    InvalidId,
    #[error("Cannot undo this operation")]
    UndoTarget,
    #[error("{0}")]
    UndoState(&'static str),
    #[error(transparent)]
    Runtime(RuntimeError),
}
impl OperationError {
    pub(crate) const fn file_input(action: &'static str, problem: FileProblem) -> Self {
        Self::FileInput { action, problem }
    }
    #[track_caller]
    pub(crate) fn path_access(action: &'static str, path: &Path, error: io::Error) -> Report<Self> {
        let input_problem = [
            (io::ErrorKind::NotFound, FileProblem::Missing),
            (io::ErrorKind::InvalidInput, FileProblem::InvalidPath),
            (io::ErrorKind::NotADirectory, FileProblem::InvalidParent),
            (io::ErrorKind::IsADirectory, FileProblem::Directory),
            (io::ErrorKind::InvalidData, FileProblem::InvalidEncoding),
        ]
        .into_iter()
        .find_map(|(kind, problem)| (kind == error.kind()).then_some(problem));
        let context = input_problem.map_or(Self::Runtime(RuntimeError::File(action)), |problem| {
            Self::file_input(action, problem)
        });
        Report::new(error)
            .change_context(context)
            .attach(RelatedPath::new(path))
    }
    pub(crate) fn expansion<Context>(error: &Report<Context>, rejection: Self) -> Self {
        if error
            .downcast_ref::<PathExpansionError>()
            .is_some_and(PathExpansionError::is_environment_failure)
        {
            Self::Runtime(RuntimeError::ExpandPath)
        } else {
            rejection
        }
    }
}
#[derive(Debug, thiserror::Error)]
pub(crate) enum FileProblem {
    #[error("file does not exist")]
    Missing,
    #[error("path does not name a readable file")]
    InvalidPath,
    #[error("path names a directory, not a file")]
    Directory,
    #[error("a parent path is not a directory")]
    InvalidParent,
    #[error("file content is not valid UTF-8")]
    InvalidEncoding,
    #[error("path points to a missing target")]
    MissingTarget,
}
#[derive(Debug)]
pub(crate) struct RelatedPath(PathBuf);
impl RelatedPath {
    pub(crate) fn new(path: &Path) -> Self {
        Self(path.to_path_buf())
    }
    pub(crate) fn path(&self) -> &Path {
        self.0.as_path()
    }
}
impl fmt::Display for RelatedPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "path: {}", self.0.display())
    }
}
