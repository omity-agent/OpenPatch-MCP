use crate::{
    operation::model::{FileState, Mutation, OperationKind},
    parser::FileHunk,
    text::policy::{CreateLineEndings, LineEndingOptions},
};
use smallvec::{SmallVec, smallvec};
use std::path::{Path, PathBuf};
pub(crate) struct PlannedHunk {
    pub(crate) mutations: SmallVec<[Mutation; 2]>,
    pub(crate) chunk_errors: Vec<String>,
}
pub(crate) fn plan_hunk(
    hunk: FileHunk,
    line_endings: LineEndingOptions,
    snapshot: &mut impl FnMut(&Path, &str) -> anyhow::Result<FileState>,
) -> anyhow::Result<PlannedHunk> {
    match hunk {
        FileHunk::Add { path, contents } => plan_add(path, contents, line_endings.create, snapshot),
        FileHunk::Delete { path } => plan_delete(path, snapshot),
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
    snapshot: &mut impl FnMut(&Path, &str) -> anyhow::Result<FileState>,
) -> anyhow::Result<PlannedHunk> {
    let observed = snapshot(&path, "Failed to inspect file before adding")?;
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
    snapshot: &mut impl FnMut(&Path, &str) -> anyhow::Result<FileState>,
) -> anyhow::Result<PlannedHunk> {
    let before = snapshot(&path, "Failed to read file to delete")?;
    if before == FileState::Missing {
        anyhow::bail!("Failed to delete file: file does not exist");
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
pub(crate) fn hunk_context(hunk: &FileHunk) -> (OperationKind, PathBuf) {
    let (path, move_path) = hunk.paths();
    match *hunk {
        FileHunk::Add {
            path: _,
            contents: _,
        } => (OperationKind::Add, path.clone()),
        FileHunk::Delete { path: _ } => (OperationKind::Delete, path.clone()),
        FileHunk::Update {
            path: _,
            move_path: _,
            chunks: _,
        } => match move_path {
            Some(destination) if destination != path => (OperationKind::Move, destination.clone()),
            _ => (OperationKind::Edit, path.clone()),
        },
    }
}
