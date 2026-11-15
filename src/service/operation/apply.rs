mod aggregation;
mod batch;
pub(super) mod durable;
pub(crate) mod files;
mod merge;
mod reversal;
pub(super) mod undo;
mod workspace;
use super::{
    OperationService,
    model::{Mutation, OperationId, OperationKind, PathRole},
    result::{Failure, FileStats, OperationOutput, Success},
};
use crate::parser::{ChunkEndings, ChunkLines, EndingSource, FileHunk, UpdateChunk};
pub(super) fn execute(service: &OperationService, patch: &str) -> OperationOutput {
    if patch.trim().is_empty() {
        return OperationOutput::failed(String::from("patch must not be empty"));
    }
    let hunks = match crate::parser::parse_patch(patch) {
        Ok(hunks) => hunks,
        Err(error) => return OperationOutput::failed(error.to_string()),
    };
    if hunks.is_empty() {
        return OperationOutput::failed(String::from("No files were modified."));
    }
    batch::execute(service, hunks)
}
pub(super) fn execute_replacement(
    service: &OperationService,
    path: &str,
    old_string: &str,
    new_string: &str,
) -> OperationOutput {
    let display_path = std::path::PathBuf::from(path);
    let expanded_path = match expanded_absolute_path(path) {
        Ok(expanded) => expanded,
        Err(error) => {
            let mut output = OperationOutput::default();
            output.push_failure(Failure::file(OperationKind::Edit, display_path, error));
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
fn expanded_absolute_path(path: &str) -> anyhow::Result<std::path::PathBuf> {
    let expanded_path = crate::path_expansion::expand_path(path)?;
    anyhow::ensure!(
        expanded_path.is_absolute(),
        "path must be absolute after expansion"
    );
    Ok(expanded_path)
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
    let change = mutation
        .change(PathRole::Source)
        .or_else(|_| mutation.change(PathRole::Single))
        .ok()?;
    change.before.contents()
}
fn after_contents(mutation: &Mutation) -> Option<&str> {
    let change = mutation
        .change(PathRole::Destination)
        .or_else(|_| mutation.change(PathRole::Single))
        .ok()?;
    change.after.contents()
}
