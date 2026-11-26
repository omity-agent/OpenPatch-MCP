use super::{HistoryError, HistoryResult, HistoryStore, native_path, payload::Digest};
use crate::operation::RelatedPath;
use crate::operation::model::{
    FileState, Mutation, OperationId, PathChange, PathRole, StoredOperation,
};
use error_stack::{Report, ResultExt as _};
use heed::RoTxn;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Record {
    pub(super) sequence: u64,
    pub(super) undo_of: Option<i64>,
    pub(super) undone_by: Option<i64>,
    pub(super) changes: Vec<Artifact>,
}
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Artifact {
    pub(super) role: PathRole,
    #[serde(with = "serde_bytes")]
    pub(super) path: Vec<u8>,
    pub(super) before: Option<Digest>,
    pub(super) after: Option<Digest>,
}
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Journal {
    pub(super) records: Vec<(i64, Record)>,
    pub(super) files: Vec<Artifact>,
}
pub(crate) struct Transition {
    pub(crate) path: PathBuf,
    pub(crate) before: FileState,
    pub(crate) after: FileState,
}
impl HistoryStore {
    pub(crate) fn load(&self, id: OperationId) -> HistoryResult<StoredOperation> {
        let transaction = self
            .env
            .read_txn()
            .change_context(HistoryError::Access("start undo history read transaction"))?;
        let record = self.available(&transaction, id)?;
        let changes = record
            .changes
            .iter()
            .map(|artifact| self.restore_artifact(&transaction, artifact))
            .collect::<HistoryResult<_>>()
            .attach_with(|| format!("operation {id}, sequence {}", record.sequence))?;
        Ok(StoredOperation { changes })
    }
    pub(super) fn available(
        &self,
        transaction: &RoTxn<'_>,
        id: OperationId,
    ) -> HistoryResult<Record> {
        let record = self
            .operations
            .get(transaction, &id.value())
            .change_context(HistoryError::Access("read operation record"))
            .attach(id)?
            .ok_or_else(|| Report::new(HistoryError::UnknownOperation(id)))?;
        if !(1..=2).contains(&record.changes.len()) {
            return Err(Report::new(HistoryError::Invalid(
                "invalid file state count in operation history",
            ))
            .attach(format!(
                "operation {id}, {} file states",
                record.changes.len()
            )));
        }
        if let Some(value) = record.undone_by {
            let undo = OperationId::from_stored(value)
                .change_context(HistoryError::Invalid(
                    "invalid undo reference in operation history",
                ))
                .attach(id)?;
            return Err(HistoryError::AlreadyUndone { original: id, undo }.into());
        }
        Ok(record)
    }
    pub(crate) fn for_undo(&self, ids: &[OperationId]) -> HistoryResult<Vec<usize>> {
        let transaction = self
            .env
            .read_txn()
            .change_context(HistoryError::Access("start undo ordering read transaction"))?;
        let mut ordered = ids
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let sequence = self
                    .operations
                    .get(&transaction, &id.value())
                    .change_context(HistoryError::Access("read operation sequence for undo"))
                    .attach(*id)?
                    .map(|record| record.sequence);
                Ok((index, sequence))
            })
            .collect::<HistoryResult<Vec<_>>>()?;
        ordered.sort_by_key(|&(index, sequence)| (core::cmp::Reverse(sequence), index));
        Ok(ordered.into_iter().map(|(index, _)| index).collect())
    }
    pub(super) fn record(
        &self,
        transaction: &mut heed::RwTxn<'_>,
        sequence: u64,
        mutation: &Mutation,
        undo_of: Option<OperationId>,
    ) -> HistoryResult<Record> {
        let changes = mutation
            .changes
            .iter()
            .map(|change| {
                self.store_artifact(
                    transaction,
                    change.role,
                    &change.path,
                    &change.before,
                    &change.after,
                )
            })
            .collect::<HistoryResult<_>>()?;
        Ok(Record {
            sequence,
            undo_of: undo_of.map(OperationId::value),
            undone_by: None,
            changes,
        })
    }
    pub(super) fn store_artifact(
        &self,
        transaction: &mut heed::RwTxn<'_>,
        role: PathRole,
        path: &std::path::Path,
        before: &FileState,
        after: &FileState,
    ) -> HistoryResult<Artifact> {
        Ok(Artifact {
            role,
            path: native_path::encode(path),
            before: self
                .retain_content(transaction, before)
                .attach("storing the before image")
                .attach_with(|| RelatedPath::new(path))?,
            after: self
                .retain_content(transaction, after)
                .attach("storing the after image")
                .attach_with(|| RelatedPath::new(path))?,
        })
    }
    pub(super) fn restore_artifact(
        &self,
        transaction: &RoTxn<'_>,
        artifact: &Artifact,
    ) -> HistoryResult<PathChange> {
        let path = native_path::decode(&artifact.path)
            .attach_with(|| format!("decoding {:?} file state", artifact.role))?;
        Ok(PathChange {
            role: artifact.role,
            before: self
                .read_content(transaction, artifact.before)
                .attach("loading the before image")
                .attach_with(|| RelatedPath::new(&path))?,
            after: self
                .read_content(transaction, artifact.after)
                .attach("loading the after image")
                .attach_with(|| RelatedPath::new(&path))?,
            path,
        })
    }
}
