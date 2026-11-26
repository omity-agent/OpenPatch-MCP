use super::{HistoryError, HistoryResult, HistoryStore, Transition, catalog::Journal, ledger};
use crate::operation::model::{Mutation, OperationId, PathRole};
use error_stack::{Report, ResultExt as _};
impl HistoryStore {
    pub(crate) fn prepare(
        &self,
        mutations: &[Mutation],
        files: &[Transition],
        undo_of: Option<OperationId>,
    ) -> HistoryResult<Vec<OperationId>> {
        if mutations.is_empty() {
            return Err(HistoryError::Invalid("cannot prepare an empty operation batch").into());
        }
        let mut transaction = self.env.write_txn().change_context(HistoryError::Access(
            "start durable intent write transaction",
        ))?;
        if !self
            .pending
            .is_empty(&transaction)
            .change_context(HistoryError::Access("check whether recovery is pending"))?
        {
            return Err(HistoryError::Invalid("operation recovery is required").into());
        }
        if let Some(target) = undo_of {
            if mutations.len() != 1 {
                return Err(
                    Report::new(HistoryError::Invalid("undo must prepare one operation")).attach(
                        format!(
                            "undoing {target} would prepare {} operations",
                            mutations.len()
                        ),
                    ),
                );
            }
            self.available(&transaction, target)?;
        }
        let mut sequence = self
            .sequence
            .get(&transaction, &0)
            .change_context(HistoryError::Access("read operation sequence counter"))?
            .unwrap_or(0);
        let mut ids = Vec::with_capacity(mutations.len());
        let mut records = Vec::with_capacity(mutations.len());
        for mutation in mutations {
            let id = ledger::allocate(self, &transaction, &ids, OperationId::random)?;
            sequence = sequence.checked_add(1).ok_or_else(|| {
                Report::new(HistoryError::Invalid("operation sequence overflow"))
                    .attach(id)
                    .attach(format!("previous sequence: {sequence}"))
            })?;
            records.push((
                id.value(),
                self.record(&mut transaction, sequence, mutation, undo_of)
                    .attach_with(|| {
                        format!(
                            "recording {} {id} at sequence {sequence}",
                            mutation.kind.tag()
                        )
                    })?,
            ));
            ids.push(id);
        }
        let artifacts = files
            .iter()
            .map(|file| {
                self.store_artifact(
                    &mut transaction,
                    PathRole::Single,
                    &file.path,
                    &file.before,
                    &file.after,
                )
            })
            .collect::<HistoryResult<_>>()?;
        let batch_ids = || format!("operation IDs: {}", OperationId::list(&ids));
        self.pending
            .put(
                &mut transaction,
                &0,
                &Journal {
                    records,
                    files: artifacts,
                },
            )
            .change_context(HistoryError::Access("write pending operation journal"))
            .attach_with(batch_ids)?;
        self.sequence
            .put(&mut transaction, &0, &sequence)
            .change_context(HistoryError::Access("store operation sequence counter"))
            .attach_with(|| format!("sequence: {sequence}"))?;
        transaction
            .commit()
            .change_context(HistoryError::Access("persist operation intent"))
            .attach_with(batch_ids)?;
        Ok(ids)
    }
    pub(crate) fn finish(&self) -> HistoryResult<Vec<OperationId>> {
        let mut transaction = self.env.write_txn().change_context(HistoryError::Access(
            "start history finalization transaction",
        ))?;
        let ids = self.finalize(&mut transaction)?;
        transaction
            .commit()
            .change_context(HistoryError::Access("commit history finalization"))?;
        Ok(ids)
    }
    pub(super) fn finalize(
        &self,
        transaction: &mut heed::RwTxn<'_>,
    ) -> HistoryResult<Vec<OperationId>> {
        let journal = self
            .pending
            .get(transaction, &0)
            .change_context(HistoryError::Access("read pending journal to finalize"))?
            .ok_or_else(|| Report::new(HistoryError::Invalid("operation intent is missing")))?;
        let mut ids = Vec::with_capacity(journal.records.len());
        for (value, record) in journal.records {
            let id = OperationId::from_stored(value)
                .change_context(HistoryError::Invalid(
                    "invalid operation ID in pending record",
                ))
                .attach_with(|| format!("pending sequence: {}", record.sequence))?;
            if let Some(target) = record.undo_of {
                let original = OperationId::from_stored(target)
                    .change_context(HistoryError::Invalid(
                        "invalid undo target in pending record",
                    ))
                    .attach(id)?;
                let mut consumed = self.available(transaction, original)?;
                consumed.undone_by = Some(value);
                self.operations
                    .put(transaction, &target, &consumed)
                    .change_context(HistoryError::Access("mark operation as undone"))
                    .attach_with(|| format!("operation {original} undone by {id}"))?;
            }
            self.chronology
                .put(transaction, &record.sequence, &value)
                .change_context(HistoryError::Access("finalize operation chronology entry"))
                .attach(id)
                .attach_with(|| format!("sequence: {}", record.sequence))?;
            self.operations
                .put(transaction, &value, &record)
                .change_context(HistoryError::Access("finalize operation record"))
                .attach(id)?;
            ids.push(id);
        }
        for artifact in journal.files {
            self.release_content(transaction, artifact.before)?;
            self.release_content(transaction, artifact.after)?;
        }
        self.pending
            .delete(transaction, &0)
            .change_context(HistoryError::Access("clear finalized operation journal"))?;
        self.prune(transaction)?;
        Ok(ids)
    }
}
