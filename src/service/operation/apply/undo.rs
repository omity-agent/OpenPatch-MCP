use super::{
    super::{
        OperationError, OperationResult, OperationService,
        model::{Mutation, OperationId, OperationKind},
        result::{FailureScope, OperationOutput, Success},
    },
    durable, reversal,
    workspace::PlannedMutation,
};
use crate::service::RuntimeError;
use error_stack::{Report, ResultExt as _};
pub(crate) fn execute(service: &OperationService, id_texts: &[String]) -> OperationOutput {
    if id_texts.is_empty() {
        return OperationOutput::failed(OperationError::EmptyUndo.into());
    }
    let guard = match service
        .begin()
        .change_context(OperationError::Runtime(RuntimeError::UndoBatch))
        .attach_with(|| format!("undo targets in request: {}", id_texts.len()))
    {
        Ok(guard) => guard,
        Err(error) => return OperationOutput::failed(error),
    };
    let mut output = OperationOutput::default();
    let mut targets = Vec::with_capacity(id_texts.len());
    for id_text in id_texts {
        match OperationId::parse(id_text) {
            Ok(id) => targets.push((id_text.clone(), id)),
            Err(error) => output.fail(FailureScope::Undo(id_text.clone()), error),
        }
    }
    let target_ids = targets
        .iter()
        .map(|target_entry| target_entry.1)
        .collect::<Vec<_>>();
    let order = match service
        .history
        .for_undo(&target_ids)
        .change_context(OperationError::Runtime(RuntimeError::OrderUndo))
        .attach_with(|| service.history.location())
        .attach_with(|| format!("undo targets: {}", OperationId::list(&target_ids)))
    {
        Ok(order) => order,
        Err(error) => {
            output.fail(FailureScope::Batch, error);
            return output;
        }
    };
    for index in order {
        let Some((id_text, target)) = targets.get(index).cloned() else {
            output.fail(
                FailureScope::Batch,
                Report::new(OperationError::Runtime(RuntimeError::Invariant(
                    "undo target ordering returned an invalid index",
                )))
                .attach(format!(
                    "index: {index}; requested targets: {}",
                    targets.len()
                )),
            );
            return output;
        };
        match commit(service, target) {
            Ok((mutation, id)) => output.push_success(success(&mutation, id, target)),
            Err(error) => output.fail(FailureScope::Undo(id_text), error),
        }
    }
    drop(guard);
    output
}
fn commit(
    service: &OperationService,
    target: OperationId,
) -> OperationResult<(Mutation, OperationId)> {
    durable::resume(&service.history)
        .change_context(OperationError::Runtime(RuntimeError::UndoBatch))?;
    let stored = service.history.load(target).map_err(|error| {
        if error.current_context().is_undo_rejection() {
            error.change_context(OperationError::UndoTarget)
        } else {
            error
                .change_context(OperationError::Runtime(RuntimeError::LoadUndo))
                .attach(service.history.location())
        }
    })?;
    let mutation = reversal::plan(&stored)?;
    let planned = PlannedMutation {
        observed: mutation
            .changes
            .iter()
            .map(|change| change.before.clone())
            .collect(),
        mutation,
    };
    let ids = durable::commit(
        &service.history,
        core::slice::from_ref(&planned),
        Some(target),
    )?;
    let id = ids.first().copied().ok_or_else(|| {
        Report::new(OperationError::Runtime(RuntimeError::Invariant(
            "undo committed without an operation ID",
        )))
    })?;
    Ok((planned.mutation, id))
}
fn success(mutation: &Mutation, id: OperationId, target: OperationId) -> Success {
    let (before, after) = super::logical_stats(mutation);
    Success::new(
        mutation.kind,
        id,
        Some(target),
        mutation.display_path.clone(),
        (mutation.kind != OperationKind::Add)
            .then_some(before)
            .flatten(),
        (mutation.kind != OperationKind::Delete)
            .then_some(after)
            .flatten(),
    )
}
