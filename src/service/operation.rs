mod apply;
mod fault;
pub(crate) mod model;
mod result;
mod store;
use super::RuntimeError;
use crate::text::policy::LineEndingOptions;
use error_stack::{Report, ResultExt as _};
pub(crate) use fault::FileProblem;
pub(crate) use fault::{OperationError, OperationResult, RelatedPath};
pub(crate) use result::{INTERNAL_FAILURE, OperationOutput, PatchToolOutput};
use store::HistoryStore;
#[derive(Debug, Clone)]
pub(crate) struct OperationService {
    history: alloc::sync::Arc<HistoryStore>,
    line_endings: LineEndingOptions,
}
impl OperationService {
    pub(crate) fn open_default(
        line_endings: LineEndingOptions,
    ) -> Result<Self, Report<RuntimeError>> {
        Self::from_history(
            HistoryStore::open_default().change_context(RuntimeError::OpenHistory)?,
            line_endings,
        )
    }
    #[cfg(test)]
    pub(crate) fn open(
        database_path: &std::path::Path,
        line_endings: LineEndingOptions,
    ) -> Result<Self, Report<RuntimeError>> {
        Self::from_history(
            HistoryStore::open(database_path).change_context(RuntimeError::OpenHistory)?,
            line_endings,
        )
    }
    fn from_history(
        history: alloc::sync::Arc<HistoryStore>,
        line_endings: LineEndingOptions,
    ) -> Result<Self, Report<RuntimeError>> {
        let service = Self {
            history,
            line_endings,
        };
        drop(service.begin()?);
        Ok(service)
    }
    fn begin(&self) -> Result<std::fs::File, Report<RuntimeError>> {
        let guard = self.history.lock().change_context(RuntimeError::Lock)?;
        apply::durable::resume(&self.history)?;
        Ok(guard)
    }
    pub(crate) fn apply(&self, patch: &str) -> OperationOutput {
        apply::execute(self, patch).finish()
    }
    pub(crate) fn replace(
        &self,
        path: &str,
        old_string: &str,
        new_string: &str,
    ) -> OperationOutput {
        apply::execute_replacement(self, path, old_string, new_string).finish()
    }
    pub(crate) fn undo(&self, ids: &[String]) -> OperationOutput {
        apply::undo::execute(self, ids).finish()
    }
}
#[cfg(test)]
#[path = "../../test/service/operation.rs"]
mod tests;
