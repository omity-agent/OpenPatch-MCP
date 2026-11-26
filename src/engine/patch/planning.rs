use super::addressing::BoundPath;
use crate::{
    operation::{
        FileProblem, OperationError, OperationResult, RelatedPath,
        model::{FileState, Mutation, OperationKind},
    },
    parser::FileHunk,
    text::policy::{CreateLineEndings, LineEndingOptions},
};
use error_stack::Report;
use smallvec::{SmallVec, smallvec};
use std::path::{Path, PathBuf};
pub(crate) struct PlannedHunk {
    pub(crate) mutations: SmallVec<[Mutation; 2]>,
    pub(crate) chunk_errors: Vec<Report<OperationError>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapshotRequest {
    ReadText(&'static str),
    VacantMoveTarget,
}
pub(crate) fn plan_hunk(
    hunk: FileHunk<BoundPath>,
    line_endings: LineEndingOptions,
    snapshot: &mut impl FnMut(&Path, SnapshotRequest) -> OperationResult<FileState>,
) -> OperationResult<PlannedHunk> {
    match hunk {
        FileHunk::Add { path, contents } => {
            plan_add(path.path, contents, line_endings.create, snapshot)
        }
        FileHunk::Delete { path } => plan_delete(path.path, snapshot),
        FileHunk::Update {
            path,
            move_path,
            chunks,
        } => super::updating::plan(path, move_path, &chunks, line_endings.edit, snapshot),
    }
}
fn plan_add(
    path: PathBuf,
    contents: String,
    line_endings: CreateLineEndings,
    snapshot: &mut impl FnMut(&Path, SnapshotRequest) -> OperationResult<FileState>,
) -> OperationResult<PlannedHunk> {
    let observed = snapshot(
        &path,
        SnapshotRequest::ReadText("Failed to inspect file before adding"),
    )?;
    let proposed_after = FileState::present(line_endings.render(contents));
    let (before, after) = if observed == proposed_after {
        (FileState::Missing, observed)
    } else {
        (observed, proposed_after)
    };
    Ok(PlannedHunk {
        mutations: smallvec![Mutation::single(OperationKind::Add, path, before, after)],
        chunk_errors: Vec::new(),
    })
}
fn plan_delete(
    path: PathBuf,
    snapshot: &mut impl FnMut(&Path, SnapshotRequest) -> OperationResult<FileState>,
) -> OperationResult<PlannedHunk> {
    const ACTION: &str = "Failed to delete file";
    let before = snapshot(&path, SnapshotRequest::ReadText(ACTION))?;
    if before == FileState::Missing {
        return Err(
            Report::new(OperationError::file_input(ACTION, FileProblem::Missing))
                .attach(RelatedPath::new(&path)),
        );
    }
    Ok(PlannedHunk {
        mutations: smallvec![Mutation::single(
            OperationKind::Delete,
            path,
            before,
            FileState::Missing,
        )],
        chunk_errors: Vec::new(),
    })
}
pub(crate) fn hunk_context(hunk: &FileHunk<impl AsRef<Path>>) -> (OperationKind, PathBuf) {
    let (source, move_path) = hunk.paths();
    let path = source.as_ref();
    match *hunk {
        FileHunk::Add {
            path: _,
            contents: _,
        } => (OperationKind::Add, path.to_path_buf()),
        FileHunk::Delete { path: _ } => (OperationKind::Delete, path.to_path_buf()),
        FileHunk::Update {
            path: _,
            move_path: _,
            chunks: _,
        } => match move_path {
            Some(destination) if destination.as_ref() != path => {
                (OperationKind::Move, destination.as_ref().to_path_buf())
            }
            _ => (OperationKind::Edit, path.to_path_buf()),
        },
    }
}
