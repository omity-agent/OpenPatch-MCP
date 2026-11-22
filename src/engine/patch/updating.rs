use super::{
    addressing::{BoundPath, verify_source_type},
    content::{DerivedText, MatchMode, derive_new_contents},
    planning::{PlannedHunk, SnapshotRequest},
};
use crate::{
    operation::model::{FileState, Mutation, OperationKind},
    parser::UpdateChunk,
    text::policy::EditLineEndings,
};
use anyhow::Context as _;
use smallvec::SmallVec;
use std::path::Path;
pub(super) fn plan(
    source: BoundPath,
    destination: Option<BoundPath>,
    chunks: &[UpdateChunk],
    line_endings: EditLineEndings,
    snapshot: &mut impl FnMut(&Path, SnapshotRequest) -> anyhow::Result<FileState>,
) -> anyhow::Result<PlannedHunk> {
    let mode = if source.relative || destination.as_ref().is_some_and(|target| target.relative) {
        anyhow::ensure!(
            !chunks.is_empty(),
            "A move with a relative path requires expected old lines or an @@ context in the source update"
        );
        verify_source_type(&source.path)?;
        MatchMode::Verified
    } else {
        MatchMode::Tolerant
    };
    let path = source.path;
    let source_observed = snapshot(
        &path,
        SnapshotRequest::ReadText("Failed to read file to update"),
    )?;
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
        let derived = derive_new_contents(original, chunks, line_endings, mode);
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
        if let Some(target) = destination.filter(|target| target.relative || target.path != path) {
            let request = if target.relative {
                SnapshotRequest::VacantMoveTarget
            } else {
                SnapshotRequest::ReadText("Failed to inspect move destination")
            };
            let destination_before = snapshot(&target.path, request)?;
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
                target.path,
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
