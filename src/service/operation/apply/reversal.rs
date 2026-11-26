use super::{
    super::{
        OperationError, OperationResult, RelatedPath,
        model::{FileState, Mutation, OperationKind, PathChange, PathRole, StoredOperation},
    },
    files, merge,
};
use crate::service::RuntimeError;
use error_stack::{Report, ResultExt as _};
use smallvec::smallvec;
pub(super) fn plan(stored: &StoredOperation) -> OperationResult<Mutation> {
    if stored.changes.len() == 1 {
        plan_single(stored)
    } else {
        plan_move(stored)
    }
}
fn plan_single(stored: &StoredOperation) -> OperationResult<Mutation> {
    let change = stored.changes.first().ok_or_else(|| {
        Report::new(OperationError::Runtime(RuntimeError::Invariant(
            "operation history has no file state",
        )))
    })?;
    let current = files::snapshot(&change.path, "Failed to read current file for undo")?;
    let result = reverse_state(&change.before, &change.after, &current)
        .attach_with(|| RelatedPath::new(&change.path))?;
    let kind = transition_kind(&current, &result);
    Ok(Mutation::single(kind, change.path.clone(), current, result))
}
fn plan_move(stored: &StoredOperation) -> OperationResult<Mutation> {
    let source = stored
        .change(PathRole::Source)
        .change_context(OperationError::Runtime(RuntimeError::LoadUndo))?;
    let destination = stored
        .change(PathRole::Destination)
        .change_context(OperationError::Runtime(RuntimeError::LoadUndo))?;
    let current_source = files::snapshot(&source.path, "Failed to inspect move source for undo")?;
    if current_source != source.after {
        return Err(Report::new(OperationError::UndoState(
            "move source path changed after the recorded operation",
        ))
        .attach(RelatedPath::new(&source.path)));
    }
    let current_destination =
        files::snapshot(&destination.path, "Failed to read moved file for undo")?;
    let current_contents = current_destination.contents().ok_or_else(|| {
        Report::new(OperationError::UndoState(
            "moved file no longer exists at its destination",
        ))
        .attach(RelatedPath::new(&destination.path))
    })?;
    let after_contents = destination.after.contents().ok_or_else(|| {
        Report::new(OperationError::Runtime(RuntimeError::Invariant(
            "move history has no destination artifact",
        )))
        .attach(RelatedPath::new(&destination.path))
    })?;
    let before_contents = source.before.contents().ok_or_else(|| {
        Report::new(OperationError::Runtime(RuntimeError::Invariant(
            "move history has no source artifact",
        )))
        .attach(RelatedPath::new(&source.path))
    })?;
    let restored = merge::reverse_contents(before_contents, after_contents, current_contents)
        .change_context(OperationError::UndoState(
            "failed to reverse changes at the move destination",
        ))
        .attach_with(|| RelatedPath::new(&destination.path))?;
    Ok(Mutation {
        kind: OperationKind::Move,
        display_path: source.path.clone(),
        changes: smallvec![
            PathChange {
                role: PathRole::Destination,
                path: source.path.clone(),
                before: current_source,
                after: FileState::present(restored),
            },
            PathChange {
                role: PathRole::Source,
                path: destination.path.clone(),
                before: current_destination,
                after: destination.before.clone(),
            },
        ],
    })
}
fn reverse_state(
    before: &FileState,
    after: &FileState,
    current: &FileState,
) -> OperationResult<FileState> {
    match (before.contents(), after.contents(), current.contents()) {
        (Some(before_contents), Some(after_contents), Some(current_contents)) => {
            Ok(FileState::present(
                merge::reverse_contents(before_contents, after_contents, current_contents)
                    .change_context(OperationError::UndoState(
                        "failed to reverse changes to the edited file",
                    ))?,
            ))
        }
        (Some(_), Some(_), None) => Err(OperationError::UndoState(
            "edited file no longer exists at its recorded path",
        )
        .into()),
        (None, Some(after_contents), Some(current_contents))
            if after_contents == current_contents =>
        {
            Ok(FileState::Missing)
        }
        (None, Some(_), Some(_)) => Err(OperationError::UndoState(
            "added file was modified after the recorded operation",
        )
        .into()),
        (None, Some(_), None) => {
            Err(OperationError::UndoState("added file is already absent").into())
        }
        (Some(_), None, None) => Ok(before.clone()),
        (Some(_), None, Some(_)) => Err(OperationError::UndoState(
            "deleted path was recreated after the recorded operation",
        )
        .into()),
        _ => Err(OperationError::Runtime(RuntimeError::Invariant(
            "unsupported or corrupt operation state transition",
        ))
        .into()),
    }
}
const fn transition_kind(before: &FileState, after: &FileState) -> OperationKind {
    match (before, after) {
        (&FileState::Missing, &FileState::Present(_)) => OperationKind::Add,
        (&FileState::Present(_), &FileState::Missing) => OperationKind::Delete,
        _ => OperationKind::Edit,
    }
}
