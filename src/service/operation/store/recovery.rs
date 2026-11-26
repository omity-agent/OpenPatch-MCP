use super::{HistoryError, HistoryResult, HistoryStore, Transition};
use crate::operation::model::OperationId;
use error_stack::ResultExt as _;
pub(in crate::service::operation) struct PendingBatch {
    pub(in crate::service::operation) ids: Vec<OperationId>,
    pub(in crate::service::operation) transitions: Vec<Transition>,
}
impl HistoryStore {
    pub(in crate::service::operation) fn recovery(&self) -> HistoryResult<Option<PendingBatch>> {
        let transaction = self
            .env
            .read_txn()
            .change_context(HistoryError::Access("start recovery read transaction"))?;
        let Some(journal) = self
            .pending
            .get(&transaction, &0)
            .change_context(HistoryError::Access("read pending operation journal"))?
        else {
            return Ok(None);
        };
        let ids = journal
            .records
            .iter()
            .map(|entry| {
                OperationId::from_stored(entry.0)
                    .change_context(HistoryError::Invalid(
                        "invalid operation ID in pending journal",
                    ))
                    .attach_with(|| format!("pending sequence: {}", entry.1.sequence))
            })
            .collect::<HistoryResult<Vec<_>>>()?;
        let transitions = journal
            .files
            .iter()
            .map(|artifact| {
                let change = self.restore_artifact(&transaction, artifact)?;
                Ok(Transition {
                    path: change.path,
                    before: change.before,
                    after: change.after,
                })
            })
            .collect::<HistoryResult<_>>()
            .attach_with(|| format!("pending operation IDs: {}", OperationId::list(&ids)))?;
        Ok(Some(PendingBatch { ids, transitions }))
    }
}
