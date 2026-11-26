use super::{
    addressing::{BoundPath, verify_source_type},
    content::{DerivedText, MatchMode, derive_new_contents},
    planning::{PlannedHunk, SnapshotRequest},
};
use crate::{
    operation::{
        FileProblem, OperationError, OperationResult, RelatedPath,
        model::{FileState, Mutation, OperationKind},
    },
    parser::UpdateChunk,
    text::policy::EditLineEndings,
};
use error_stack::Report;
use smallvec::SmallVec;
use std::path::Path;
pub(super) fn plan(
    source: BoundPath,
    destination: Option<BoundPath>,
    chunks: &[UpdateChunk],
    line_endings: EditLineEndings,
    snapshot: &mut impl FnMut(&Path, SnapshotRequest) -> OperationResult<FileState>,
) -> OperationResult<PlannedHunk> {
    const ACTION: &str = "Failed to read file to update";
    let mode = if source.relative || destination.as_ref().is_some_and(|target| target.relative) {
        if chunks.is_empty() {
            return Err(
                Report::new(OperationError::UnverifiedMove).attach(RelatedPath::new(&source.path))
            );
        }
        verify_source_type(&source.path)?;
        MatchMode::Verified
    } else {
        MatchMode::Tolerant
    };
    let path = source.path;
    let source_observed = snapshot(&path, SnapshotRequest::ReadText(ACTION))?;
    let original = source_observed.contents().ok_or_else(|| {
        Report::new(OperationError::file_input(ACTION, FileProblem::Missing))
            .attach(RelatedPath::new(&path))
    })?;
    let (source_before, source_after, chunk_errors, applied_chunks) = if chunks.is_empty() {
        (
            source_observed.clone(),
            source_observed.clone(),
            Vec::new(),
            1,
        )
    } else {
        let derived = derive_new_contents(original, chunks, line_endings, mode);
        let file_state = |text, policy: EditLineEndings| match text {
            DerivedText::Original if policy.forced_sequence().is_none() => source_observed.clone(),
            DerivedText::Original => FileState::present(policy.render(original.to_owned())),
            DerivedText::Modified(modified) => FileState::present(modified),
        };
        (
            file_state(derived.before_contents, EditLineEndings::Preserve),
            file_state(derived.contents, line_endings),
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
