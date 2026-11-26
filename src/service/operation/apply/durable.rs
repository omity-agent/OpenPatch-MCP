use super::{files, workspace::PlannedMutation};
use crate::{
    operation::{
        OperationError, OperationResult, RelatedPath,
        model::OperationId,
        store::{HistoryStore, Transition},
    },
    service::RuntimeError,
};
use error_stack::{Report, ResultExt as _};
use indexmap::{IndexMap, map::Entry};
use rustc_hash::FxBuildHasher;
pub(super) fn commit(
    history: &HistoryStore,
    planned: &[PlannedMutation],
    undo_of: Option<OperationId>,
) -> OperationResult<Vec<OperationId>> {
    let operation_count = || format!("planned operations: {}", planned.len());
    let transitions = collapse(planned)
        .change_context(OperationError::Runtime(RuntimeError::Plan))
        .attach_with(operation_count)?;
    files::verify(&transitions)
        .change_context(OperationError::Runtime(RuntimeError::File(
            "failed to verify files before persisting operation intent",
        )))
        .attach_with(operation_count)?;
    let mutations = planned
        .iter()
        .map(|entry| entry.mutation.clone())
        .collect::<Vec<_>>();
    let ids = history
        .prepare(&mutations, &transitions, undo_of)
        .change_context(OperationError::Runtime(RuntimeError::Prepare))
        .attach_with(|| history.location())
        .attach_with(operation_count)
        .attach_with(|| {
            format!(
                "files in batch: {}; undo target: {undo_of:?}",
                transitions.len()
            )
        })?;
    let pending_ids = || format!("pending operation IDs: {}", OperationId::list(&ids));
    files::publish(&transitions)
        .change_context(OperationError::Runtime(RuntimeError::Publish))
        .attach_with(pending_ids)
        .attach_with(|| history.location())?;
    history
        .finish()
        .change_context(OperationError::Runtime(RuntimeError::Finalize))
        .attach_with(pending_ids)
        .attach_with(|| history.location())
}
pub(crate) fn resume(history: &HistoryStore) -> Result<(), Report<RuntimeError>> {
    let Some(pending) = history
        .recovery()
        .change_context(RuntimeError::ReadRecovery)
        .attach_with(|| history.location())?
    else {
        return Ok(());
    };
    let pending_ids = || format!("pending operation IDs: {}", OperationId::list(&pending.ids));
    eprintln!(
        "warning: completing an interrupted operation batch ({})",
        pending_ids()
    );
    files::publish(&pending.transitions)
        .change_context(RuntimeError::Recover)
        .attach("restore conflicting files to their recorded state before retrying")
        .attach_with(pending_ids)
        .attach_with(|| history.location())?;
    for id in history
        .finish()
        .change_context(RuntimeError::FinishRecovery)
        .attach_with(pending_ids)
        .attach_with(|| history.location())?
    {
        eprintln!("recovered operation: {id}");
    }
    Ok(())
}
pub(super) fn collapse(
    planned: &[PlannedMutation],
) -> Result<Vec<Transition>, Report<RuntimeError>> {
    let mut transitions: IndexMap<&std::path::Path, Transition, FxBuildHasher> =
        IndexMap::default();
    for planned_mutation in planned {
        if planned_mutation.observed.len() != planned_mutation.mutation.changes.len() {
            return Err(Report::new(RuntimeError::Invariant(
                "file operation state count does not match its path count",
            ))
            .attach(RelatedPath::new(&planned_mutation.mutation.display_path))
            .attach(format!(
                "{} observed states, {} path changes",
                planned_mutation.observed.len(),
                planned_mutation.mutation.changes.len()
            )));
        }
        for (change, observed) in planned_mutation
            .mutation
            .changes
            .iter()
            .zip(&planned_mutation.observed)
        {
            match transitions.entry(change.path.as_path()) {
                Entry::Occupied(mut entry) => {
                    let transition = entry.get_mut();
                    if transition.after != *observed {
                        return Err(Report::new(RuntimeError::Invariant(
                            "discontinuous file operation plan",
                        ))
                        .attach(RelatedPath::new(&change.path)));
                    }
                    transition.after = change.after.clone();
                }
                Entry::Vacant(entry) => {
                    entry.insert(Transition {
                        path: change.path.clone(),
                        before: observed.clone(),
                        after: change.after.clone(),
                    });
                }
            }
        }
    }
    transitions.sort_by_key(|_, transition| transition.after.contents().is_none());
    Ok(transitions.into_values().collect())
}
