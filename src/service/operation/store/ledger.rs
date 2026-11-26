use super::{HistoryError, HistoryResult, HistoryStore, RETAINED_OPERATIONS};
use crate::operation::model::OperationId;
use error_stack::{Report, ResultExt as _};
use heed::RoTxn;
impl HistoryStore {
    pub(super) fn prune(&self, transaction: &mut heed::RwTxn<'_>) -> HistoryResult<()> {
        while self
            .chronology
            .len(transaction)
            .change_context(HistoryError::Access("count operation chronology entries"))?
            > RETAINED_OPERATIONS
        {
            let (sequence, id) = self
                .chronology
                .first(transaction)
                .change_context(HistoryError::Access("read oldest chronology entry"))?
                .ok_or_else(|| {
                    Report::new(HistoryError::Invalid(
                        "operation chronology is unexpectedly empty",
                    ))
                })?;
            let locate = || format!("oldest sequence: {sequence}, stored ID: {id}");
            let record = self
                .operations
                .get(transaction, &id)
                .change_context(HistoryError::Access("read operation record to prune"))
                .attach_with(locate)?
                .ok_or_else(|| {
                    Report::new(HistoryError::Invalid(
                        "operation chronology references missing history",
                    ))
                    .attach(locate())
                })?;
            for change in record.changes {
                self.release_content(transaction, change.before)
                    .attach_with(locate)?;
                self.release_content(transaction, change.after)
                    .attach_with(locate)?;
            }
            self.operations
                .delete(transaction, &id)
                .change_context(HistoryError::Access("remove expired operation record"))
                .attach_with(locate)?;
            self.chronology
                .delete(transaction, &sequence)
                .change_context(HistoryError::Access("remove expired chronology entry"))
                .attach_with(locate)?;
        }
        Ok(())
    }
}
pub(super) fn allocate(
    store: &HistoryStore,
    transaction: &RoTxn<'_>,
    reserved: &[OperationId],
    mut generate: impl FnMut() -> OperationId,
) -> HistoryResult<OperationId> {
    const MAX_ATTEMPTS: usize = 16;
    for _ in 0..MAX_ATTEMPTS {
        let id = generate();
        if !reserved.contains(&id)
            && store
                .operations
                .get(transaction, &id.value())
                .change_context(HistoryError::Access("check operation ID allocation"))
                .attach(id)?
                .is_none()
        {
            return Ok(id);
        }
        eprintln!("warning: operation ID collision: {id}");
    }
    Err(
        Report::new(HistoryError::Access("allocate a unique operation ID")).attach(format!(
            "attempted {MAX_ATTEMPTS} allocations; {} IDs reserved in current batch",
            reserved.len()
        )),
    )
}
