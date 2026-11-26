use super::{
    super::{
        OperationError, OperationService,
        result::{FailureScope, OperationOutput},
    },
    durable, success, workspace,
};
use crate::{parser::FileHunk, service::RuntimeError};
use error_stack::ResultExt as _;
pub(super) fn execute(service: &OperationService, hunks: Vec<FileHunk>) -> OperationOutput {
    let mut output = OperationOutput::default();
    let guard = match service
        .begin()
        .change_context(OperationError::Runtime(RuntimeError::ApplyBatch))
        .attach_with(|| format!("file hunks in request: {}", hunks.len()))
    {
        Ok(guard) => guard,
        Err(error) => return OperationOutput::failed(error),
    };
    let plan = match workspace::plan(hunks, service.line_endings, &mut output) {
        Ok(plan) => plan,
        Err(error) => {
            output.fail(
                FailureScope::Batch,
                error.change_context(OperationError::Runtime(RuntimeError::Plan)),
            );
            return output;
        }
    };
    if plan.eliminated_all {
        output.fail(
            FailureScope::Batch,
            OperationError::NoEffectiveChanges.into(),
        );
    }
    if !plan.mutations.is_empty() {
        match durable::commit(&service.history, &plan.mutations, None) {
            Ok(ids) => {
                for (planned, id) in plan.mutations.iter().zip(ids) {
                    output.push_success(success(&planned.mutation, id));
                }
            }
            Err(error) => output.fail(FailureScope::Batch, error),
        }
    }
    drop(guard);
    output
}
