mod aggregation;
mod batch;
pub(super) mod durable;
pub(crate) mod files;
mod merge;
mod reversal;
pub(super) mod undo;
mod workspace;
use super::{
    OperationError, OperationService,
    model::{Mutation, OperationId, OperationKind, PathRole},
    result::{FailureScope, FileStats, OperationOutput, Success},
};
use crate::parser::{ChunkEndings, ChunkLines, EndingSource, FileHunk, UpdateChunk};
pub(super) use merge::MergeError;
pub(super) fn execute(service: &OperationService, patch: &str) -> OperationOutput {
    if patch.trim().is_empty() {
        return OperationOutput::failed(OperationError::EmptyPatch.into());
    }
    let hunks = match crate::parser::parse_patch(patch) {
        Ok(hunks) => hunks,
        Err(error) => {
            let context = OperationError::expansion(&error, OperationError::Parse);
            return OperationOutput::failed(error.change_context(context));
        }
    };
    if hunks.is_empty() {
        return OperationOutput::failed(OperationError::NoFiles.into());
    }
    batch::execute(service, hunks)
}
pub(super) fn execute_replacement(
    service: &OperationService,
    path: &str,
    old_string: &str,
    new_string: &str,
) -> OperationOutput {
    let expanded_path = match crate::path_expansion::expand_path(path) {
        Ok(expanded) => expanded,
        Err(error) => {
            let mut output = OperationOutput::default();
            let context = OperationError::expansion(&error, OperationError::ExpandPath);
            output.fail(
                FailureScope::File(OperationKind::Edit, path.into()),
                error.change_context(context),
            );
            return output;
        }
    };
    let (old_lines, old_endings) = replacement_lines(old_string);
    let (new_lines, new_endings) = replacement_lines(new_string);
    batch::execute(
        service,
        vec![FileHunk::Update {
            path: expanded_path,
            move_path: None,
            chunks: vec![UpdateChunk {
                patch_line: None,
                change_context: None,
                old_lines,
                new_lines,
                old_endings,
                new_endings,
                is_end_of_file: false,
            }],
        }],
    )
}
fn replacement_lines(value: &str) -> (ChunkLines, ChunkEndings) {
    crate::text::lines(value)
        .map(|line| (line.content.to_owned(), EndingSource::Input(line.ending)))
        .unzip()
}
fn success(mutation: &Mutation, id: OperationId) -> Success {
    let (before, after) = logical_stats(mutation);
    Success::new(
        mutation.kind,
        id,
        None,
        mutation.display_path.clone(),
        (mutation.kind != OperationKind::Add)
            .then_some(before)
            .flatten(),
        (mutation.kind != OperationKind::Delete)
            .then_some(after)
            .flatten(),
    )
}
pub(super) fn logical_stats(mutation: &Mutation) -> (Option<FileStats>, Option<FileStats>) {
    let before = before_contents(mutation).map(FileStats::from_contents);
    let after = after_contents(mutation).map(FileStats::from_contents);
    (before, after)
}
fn before_contents(mutation: &Mutation) -> Option<&str> {
    let role = if mutation.kind == OperationKind::Move {
        PathRole::Source
    } else {
        PathRole::Single
    };
    let change = mutation.changes.iter().find(|change| change.role == role)?;
    change.before.contents()
}
fn after_contents(mutation: &Mutation) -> Option<&str> {
    let role = if mutation.kind == OperationKind::Move {
        PathRole::Destination
    } else {
        PathRole::Single
    };
    let change = mutation.changes.iter().find(|change| change.role == role)?;
    change.after.contents()
}
