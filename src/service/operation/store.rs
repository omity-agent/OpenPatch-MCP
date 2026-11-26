use super::model::OperationId;
use catalog::{Journal, Record};
use error_stack::Report;
use heed::{
    Database, Env,
    byteorder::BigEndian,
    types::{Bytes, I64, SerdeRmp, U8, U64},
};
use payload::Blob;
use std::path::PathBuf;
mod catalog;
mod environment;
mod intent;
mod ledger;
mod native_path;
mod payload;
mod recovery;
pub(super) use catalog::Transition;
#[cfg(test)]
#[path = "../../../test/persistence.rs"]
mod tests;
const RETAINED_OPERATIONS: u64 = 1000;
type IdKey = I64<BigEndian>;
type Counter = U64<BigEndian>;
type HistoryResult<T> = Result<T, Report<HistoryError>>;
#[derive(Debug, thiserror::Error)]
pub(super) enum HistoryError {
    #[error("failed to {0}")]
    Access(&'static str),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("history registry lock is poisoned")]
    RegistryPoisoned,
    #[error("unknown operation ID: {0}")]
    UnknownOperation(OperationId),
    #[error("operation ID {original} was already undone by {undo}")]
    AlreadyUndone {
        original: OperationId,
        undo: OperationId,
    },
}
impl HistoryError {
    pub(super) const fn is_undo_rejection(&self) -> bool {
        matches!(
            *self,
            Self::UnknownOperation(_)
                | Self::AlreadyUndone {
                    original: _,
                    undo: _
                }
        )
    }
}
#[derive(Debug)]
pub(super) struct HistoryStore {
    path: PathBuf,
    env: Env,
    operations: Database<'static, IdKey, SerdeRmp<Record>>,
    chronology: Database<'static, Counter, IdKey>,
    contents: Database<'static, Bytes, SerdeRmp<Blob>>,
    references: Database<'static, Bytes, Counter>,
    pending: Database<'static, U8, SerdeRmp<Journal>>,
    sequence: Database<'static, U8, Counter>,
}
