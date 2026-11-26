use super::{HistoryError, HistoryResult, HistoryStore};
use crate::operation::RelatedPath;
use alloc::sync::{Arc, Weak};
use directories::ProjectDirs;
use error_stack::{Report, ResultExt as _};
use heed::{CommitOrAbort, EnvOpenOptions};
use rustc_hash::FxHashMap;
use std::{
    fs::{self, File},
    path::Path,
    sync::{LazyLock, Mutex},
};
static OPEN_STORES: LazyLock<Mutex<FxHashMap<std::path::PathBuf, Weak<HistoryStore>>>> =
    LazyLock::new(|| Mutex::new(FxHashMap::default()));
impl HistoryStore {
    pub(crate) fn open_default() -> HistoryResult<Arc<Self>> {
        let directories = ProjectDirs::from("", "", env!("CARGO_PKG_NAME")).ok_or_else(|| {
            Report::new(HistoryError::Access(
                "locate the user application data directory",
            ))
        })?;
        Self::open(&directories.data_local_dir().join("history.lmdb"))
    }
    pub(crate) fn open(path: &Path) -> HistoryResult<Arc<Self>> {
        Self::open_configured(path).attach_with(|| RelatedPath::new(path))
    }
    fn open_configured(path: &Path) -> HistoryResult<Arc<Self>> {
        const MAP_SIZE: &str = "OPENPATCH_HISTORY_MAP_MIB";
        let capacity = match std::env::var("OPENPATCH_HISTORY_MAP_MIB") {
            Ok(value) => value
                .parse::<usize>()
                .change_context(HistoryError::Invalid(
                    "OPENPATCH_HISTORY_MAP_MIB must be a positive integer",
                ))
                .attach_with(|| format!("{MAP_SIZE}={value:?}"))?,
            Err(std::env::VarError::NotPresent) => 1024,
            Err(error) => {
                return Err(Report::new(error)
                    .change_context(HistoryError::Access("read OPENPATCH_HISTORY_MAP_MIB")));
            }
        };
        if capacity < 64 {
            return Err(Report::new(HistoryError::Invalid(
                "OPENPATCH_HISTORY_MAP_MIB must be at least 64",
            ))
            .attach(format!("{MAP_SIZE}={capacity}")));
        }
        let map_size = capacity.checked_mul(1024 * 1024).ok_or_else(|| {
            Report::new(HistoryError::Invalid("history map size overflow"))
                .attach(format!("{MAP_SIZE}={capacity}"))
        })?;
        Self::open_capacity(path, map_size)
    }
    pub(super) fn open_capacity(path: &Path, map_size: usize) -> HistoryResult<Arc<Self>> {
        Self::open_environment(path, map_size)
            .attach_with(|| RelatedPath::new(path))
            .attach_with(|| format!("requested map size: {map_size} bytes"))
    }
    fn open_environment(path: &Path, map_size: usize) -> HistoryResult<Arc<Self>> {
        fs::create_dir_all(path)
            .change_context(HistoryError::Access("create history directory"))?;
        let canonical = path
            .canonicalize()
            .change_context(HistoryError::Access("canonicalize history directory"))?;
        let mut registry = OPEN_STORES.lock().map_err(|poisoned| {
            Report::new(HistoryError::RegistryPoisoned).attach(format!(
                "registered history environments: {}",
                poisoned.get_ref().len()
            ))
        })?;
        if let Some(weak) = registry.get(&canonical)
            && let Some(existing) = weak.upgrade()
        {
            let active_size = existing.env.info().map_size;
            if active_size != map_size {
                return Err(Report::new(HistoryError::Invalid(
                    "close all history handles before changing the map size",
                ))
                .attach(format!("active map size: {active_size} bytes")));
            }
            return Ok(existing);
        }
        registry.retain(|_, store| store.strong_count() != 0);
        if let Some(closing) = heed::env_closing_event(&canonical) {
            closing.wait();
        }
        let guard = lock_directory(&canonical)?;
        if canonical.to_str().is_none() {
            return Err(
                Report::new(HistoryError::Invalid("history path must be valid Unicode"))
                    .attach(RelatedPath::new(&canonical)),
            );
        }
        let env = unsafe {
            EnvOpenOptions::new()
                .map_size(map_size)
                .max_dbs(6)
                .open(&canonical)
        }
        .change_context(HistoryError::Access("open the LMDB environment"))
        .attach_with(|| RelatedPath::new(&canonical))?;
        let stale_readers = env
            .clear_stale_readers()
            .change_context(HistoryError::Access("clear stale history readers"))?;
        if stale_readers != 0 {
            eprintln!("warning: cleared {stale_readers} stale history readers");
        }
        let transaction = env.write_txn().change_context(HistoryError::Access(
            "begin history initialization transaction",
        ))?;
        let (operations, chronology, contents, references, pending, sequence) = env
            .create_databases_and_commit(transaction, |opener, writer| -> heed::Result<_> {
                Ok(CommitOrAbort::<_, ()>::Commit((
                    opener.create_database(writer, Some("operations"))?,
                    opener.create_database(writer, Some("chronology"))?,
                    opener.create_database(writer, Some("contents"))?,
                    opener.create_database(writer, Some("references"))?,
                    opener.create_database(writer, Some("pending"))?,
                    opener.create_database(writer, Some("sequence"))?,
                )))
            })
            .change_context(HistoryError::Access("initialize history tables"))?
            .unwrap_commit();
        let store = Self {
            path: canonical,
            operations,
            chronology,
            contents,
            references,
            pending,
            sequence,
            env,
        };
        let shared = Arc::new(store);
        registry.insert(shared.path.clone(), Arc::downgrade(&shared));
        drop(guard);
        drop(registry);
        Ok(shared)
    }
    pub(crate) fn lock(&self) -> HistoryResult<File> {
        lock_directory(&self.path)
    }
    pub(in crate::service::operation) fn location(&self) -> RelatedPath {
        RelatedPath::new(&self.path)
    }
}
fn lock_directory(path: &Path) -> HistoryResult<File> {
    let lock_path = path.join("operations.lock");
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .change_context(HistoryError::Access("open operation history lock file"))
        .attach_with(|| RelatedPath::new(&lock_path))?;
    file.lock()
        .change_context(HistoryError::Access("lock operation history"))
        .attach_with(|| RelatedPath::new(&lock_path))?;
    Ok(file)
}
