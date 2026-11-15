use super::{
    content::{DerivedText, derive_new_contents},
    planning::PlannedHunk,
};
use crate::{
    operation::model::{FileState, Mutation, OperationKind},
    parser::UpdateChunk,
    text::policy::EditLineEndings,
};
use anyhow::Context as _;
use smallvec::SmallVec;
use std::path::{Path, PathBuf};
pub(super) fn plan(
    path: PathBuf,
    move_path: Option<PathBuf>,
    chunks: &[UpdateChunk],
    line_endings: EditLineEndings,
    snapshot: &mut impl FnMut(&Path, &str) -> anyhow::Result<FileState>,
) -> anyhow::Result<PlannedHunk> {
    let source_observed = snapshot(&path, "Failed to read file to update")?;
    let original = source_observed
        .contents()
        .context("Failed to read file to update: file does not exist")?;
    let (source_before, source_after, chunk_errors, applied_chunks) = if chunks.is_empty() {
        (
            source_observed.clone(),
            source_observed.clone(),
            Vec::new(),
            1,
        )
    } else {
        let derived = derive_new_contents(original, chunks, line_endings);
        (
            state_from_derived(
                derived.before_contents,
                &source_observed,
                EditLineEndings::Preserve,
            ),
            state_from_derived(derived.contents, &source_observed, line_endings),
            derived.errors,
            derived.applied_chunks,
        )
    };
    let mut mutations = SmallVec::new();
    if applied_chunks != 0 {
        if let Some(destination) = move_path.filter(|destination| destination != &path) {
            let destination_before = snapshot(&destination, "Failed to inspect move destination")?;
            if source_before != source_after || source_observed != source_after {
                mutations.push(Mutation::single(
                    OperationKind::Edit,
                    path.clone(),
                    source_before,
                    source_after.clone(),
                ));
            }
            mutations.push(Mutation::moved(
                path,
                destination,
                source_after,
                destination_before,
            ));
        } else {
            mutations.push(Mutation::single(
                OperationKind::Edit,
                path,
                source_before,
                source_after,
            ));
        }
    }
    Ok(PlannedHunk {
        mutations,
        chunk_errors,
    })
}
fn state_from_derived(
    derived: DerivedText,
    original: &FileState,
    line_endings: EditLineEndings,
) -> FileState {
    match derived {
        DerivedText::Original if line_endings.forced_sequence().is_none() => original.clone(),
        DerivedText::Original => FileState::present(
            line_endings.render(
                original
                    .contents()
                    .unwrap_or_else(|| panic!("updated file must exist"))
                    .to_owned(),
            ),
        ),
        DerivedText::Modified(modified) => FileState::present(modified),
    }
}
