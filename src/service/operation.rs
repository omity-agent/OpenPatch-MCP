mod apply;
pub(crate) mod model;
mod result;
mod store;
use crate::text::policy::LineEndingOptions;
pub(crate) use result::PathContext;
pub(crate) use result::{OperationOutput, PatchToolOutput};
use store::HistoryStore;
#[derive(Debug, Clone)]
pub(crate) struct OperationService {
    history: alloc::sync::Arc<HistoryStore>,
    line_endings: LineEndingOptions,
}
impl OperationService {
    pub(crate) fn open_default(line_endings: LineEndingOptions) -> anyhow::Result<Self> {
        Self::from_history(HistoryStore::open_default()?, line_endings)
    }
    #[cfg(test)]
    pub(crate) fn open(
        database_path: &std::path::Path,
        line_endings: LineEndingOptions,
    ) -> anyhow::Result<Self> {
        Self::from_history(HistoryStore::open(database_path)?, line_endings)
    }
    fn from_history(
        history: alloc::sync::Arc<HistoryStore>,
        line_endings: LineEndingOptions,
    ) -> anyhow::Result<Self> {
        let service = Self {
            history,
            line_endings,
        };
        drop(service.begin()?);
        Ok(service)
    }
    fn begin(&self) -> anyhow::Result<std::fs::File> {
        let guard = self.history.lock()?;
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
