use super::{HistoryError, HistoryResult, HistoryStore};
use crate::operation::model::FileState;
use error_stack::{Report, ResultExt as _};
use heed::{RoTxn, RwTxn};
use serde::{Deserialize, Serialize};
pub(super) type Digest = [u8; blake3::OUT_LEN];
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Blob {
    raw_len: usize,
    compressed: bool,
    #[serde(with = "serde_bytes")]
    payload: Vec<u8>,
}
impl Blob {
    fn encode(contents: &str) -> Self {
        let bytes = contents.as_bytes();
        let compressed = lz4_flex::block::compress(bytes);
        if compressed.len() < bytes.len() {
            Self {
                raw_len: bytes.len(),
                compressed: true,
                payload: compressed,
            }
        } else {
            Self {
                raw_len: bytes.len(),
                compressed: false,
                payload: bytes.to_vec(),
            }
        }
    }
    fn decode(self, digest: Digest) -> HistoryResult<String> {
        let bytes = if self.compressed {
            lz4_flex::block::decompress(&self.payload, self.raw_len)
                .change_context(HistoryError::Access("decompress operation history content"))
                .attach_with(|| {
                    format!(
                        "{} compressed bytes, {} expected bytes",
                        self.payload.len(),
                        self.raw_len
                    )
                })?
        } else {
            self.payload
        };
        if bytes.len() != self.raw_len {
            return Err(Report::new(HistoryError::Invalid(
                "invalid operation history content length",
            ))
            .attach(format!(
                "expected {} bytes, got {}",
                self.raw_len,
                bytes.len()
            )));
        }
        let actual = blake3::hash(&bytes);
        if actual.as_bytes() != &digest {
            return Err(Report::new(HistoryError::Invalid(
                "operation history content digest mismatch",
            ))
            .attach(format!("actual digest: {actual}")));
        }
        String::from_utf8(bytes).change_context(HistoryError::Invalid(
            "operation history content is not valid UTF-8",
        ))
    }
}
impl HistoryStore {
    pub(super) fn read_content(
        &self,
        transaction: &RoTxn<'_>,
        digest: Option<Digest>,
    ) -> HistoryResult<FileState> {
        let Some(key) = digest else {
            return Ok(FileState::Missing);
        };
        let locate = || digest_label(key);
        let blob = self
            .contents
            .get(transaction, &key)
            .change_context(HistoryError::Access("read operation content"))
            .attach_with(locate)?
            .ok_or_else(|| {
                Report::new(HistoryError::Invalid(
                    "operation history references missing content",
                ))
                .attach(locate())
            })?;
        Ok(FileState::present(blob.decode(key).attach_with(locate)?))
    }
    pub(super) fn retain_content(
        &self,
        transaction: &mut RwTxn<'_>,
        state: &FileState,
    ) -> HistoryResult<Option<Digest>> {
        let Some(contents) = state.contents() else {
            return Ok(None);
        };
        let hash = blake3::hash(contents.as_bytes());
        let digest = *hash.as_bytes();
        let locate = || digest_label(digest);
        let previous = self
            .references
            .get(transaction, &digest)
            .change_context(HistoryError::Access(
                "read content reference count to retain",
            ))
            .attach_with(locate)?;
        let count = if let Some(existing) = previous {
            existing.checked_add(1).ok_or_else(|| {
                Report::new(HistoryError::Invalid("content reference count overflow"))
                    .attach(locate())
            })?
        } else {
            self.contents
                .put(transaction, &digest, &Blob::encode(contents))
                .change_context(HistoryError::Access("store operation content"))
                .attach_with(locate)
                .attach_with(|| format!("uncompressed content length: {} bytes", contents.len()))?;
            1
        };
        self.references
            .put(transaction, &digest, &count)
            .change_context(HistoryError::Access(
                "store retained content reference count",
            ))
            .attach_with(locate)
            .attach_with(|| format!("new reference count: {count}"))?;
        Ok(Some(digest))
    }
    pub(super) fn release_content(
        &self,
        transaction: &mut RwTxn<'_>,
        digest: Option<Digest>,
    ) -> HistoryResult<()> {
        let Some(key) = digest else {
            return Ok(());
        };
        self.release_reference(transaction, &key)
            .attach_with(|| digest_label(key))
    }
    fn release_reference(&self, transaction: &mut RwTxn<'_>, key: &Digest) -> HistoryResult<()> {
        let count = self
            .references
            .get(transaction, key)
            .change_context(HistoryError::Access(
                "read content reference count to release",
            ))?
            .ok_or_else(|| Report::new(HistoryError::Invalid("missing content reference count")))?;
        let remaining = count.checked_sub(1).ok_or_else(|| {
            Report::new(HistoryError::Invalid("content reference count underflow"))
        })?;
        if remaining == 0 {
            if !self
                .contents
                .delete(transaction, key)
                .change_context(HistoryError::Access("remove unreferenced content"))?
            {
                return Err(HistoryError::Invalid("missing referenced content").into());
            }
            self.references
                .delete(transaction, key)
                .change_context(HistoryError::Access("remove content reference count"))?;
        } else {
            self.references
                .put(transaction, key, &remaining)
                .change_context(HistoryError::Access(
                    "update released content reference count",
                ))
                .attach_with(|| format!("new reference count: {remaining}"))?;
        }
        Ok(())
    }
}
fn digest_label(digest: Digest) -> String {
    format!("content digest: {}", blake3::Hash::from_bytes(digest))
}
