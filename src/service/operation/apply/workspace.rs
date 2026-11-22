use super::{
    super::{
        PathContext,
        model::{FileState, FileStates, Mutation, OperationKind, PathRole},
        result::Failure,
    },
    files,
};
use crate::{
    parser::FileHunk,
    patch::{SnapshotRequest, WorkingDirectory},
    text::policy::LineEndingOptions,
};
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use std::path::{Path, PathBuf};
pub(super) struct PlannedMutation {
    pub(super) mutation: Mutation,
    pub(super) observed: FileStates,
}
pub(super) struct BatchPlan {
    pub(super) mutations: Vec<PlannedMutation>,
    pub(super) failures: Vec<Failure>,
    pub(super) eliminated_all: bool,
}
#[derive(Default)]
pub(super) struct Workspace {
    pub(super) files: IndexMap<PathBuf, VirtualFile, FxBuildHasher>,
    pub(super) mutation_count: usize,
    pub(super) completed: Vec<PlannedMutation>,
    moving: Option<bool>,
}
pub(super) struct VirtualFile {
    pub(super) observed: FileState,
    pub(super) current: FileState,
    pub(super) origin: Option<PathBuf>,
    pub(super) logical_before: Option<FileState>,
    pub(super) first_order: usize,
}
pub(super) fn plan(hunks: Vec<FileHunk>, line_endings: LineEndingOptions) -> BatchPlan {
    let mut workspace = Workspace::default();
    let mut failures = Vec::new();
    let directory = WorkingDirectory::default();
    for hunk in hunks {
        let (original_kind, original_path) = crate::patch::hunk_context(&hunk);
        let resolved = match directory.bind_hunk(hunk) {
            Ok(resolved) => resolved,
            Err(error) => {
                failures.push(Failure::file(original_kind, original_path, error));
                continue;
            }
        };
        let (kind, path) = crate::patch::hunk_context(&resolved);
        let chunk_path = resolved.paths().0.as_ref().to_path_buf();
        let planned =
            crate::patch::plan_hunk(resolved, line_endings, &mut |snapshot_path, request| {
                workspace.snapshot(snapshot_path, request)
            });
        match planned {
            Ok(planned_hunk) => {
                for reason in planned_hunk.chunk_errors {
                    failures.push(Failure::file(
                        OperationKind::Edit,
                        chunk_path.clone(),
                        reason,
                    ));
                }
                for mutation in planned_hunk.mutations {
                    let mutation_kind = mutation.kind;
                    let mutation_path = mutation.display_path.clone();
                    if let Err(error) = workspace.record(mutation) {
                        failures.push(Failure::file(mutation_kind, mutation_path, error));
                        break;
                    }
                }
            }
            Err(error) => failures.push(Failure::file(kind, path, error)),
        }
    }
    let mutation_count = workspace.mutation_count;
    let mutations = workspace.finish();
    BatchPlan {
        eliminated_all: mutation_count != 0 && mutations.is_empty(),
        mutations,
        failures,
    }
}
impl Workspace {
    fn snapshot(&mut self, path: &Path, request: SnapshotRequest) -> anyhow::Result<FileState> {
        if let Some(file) = self.files.get(path) {
            if request == SnapshotRequest::VacantMoveTarget {
                require_vacant_destination(path, file.current == FileState::Missing)?;
            }
            return Ok(file.current.clone());
        }
        let observed = match request {
            SnapshotRequest::ReadText(action) => files::snapshot(path, action)?,
            SnapshotRequest::VacantMoveTarget => {
                let missing = files::is_missing(path).map_err(|error| {
                    PathContext::new("Failed to inspect relative move destination", path)
                        .with_source(error)
                })?;
                require_vacant_destination(path, missing)?;
                FileState::Missing
            }
        };
        let origin = matches!(observed, FileState::Present(_)).then(|| path.to_owned());
        self.files.insert(
            path.to_owned(),
            VirtualFile {
                observed: observed.clone(),
                current: observed.clone(),
                origin,
                logical_before: None,
                first_order: 0,
            },
        );
        Ok(observed)
    }
    fn record(&mut self, mutation: Mutation) -> anyhow::Result<()> {
        let moving = mutation.kind == OperationKind::Move;
        if self.moving.is_some_and(|previous| previous != moving) {
            self.flush();
        }
        self.moving = Some(moving);
        let order = self.mutation_count;
        self.mutation_count = self
            .mutation_count
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("too many patch operations"))?;
        let moved = if mutation.changes.len() == 2 {
            let source = mutation.change(PathRole::Source)?;
            let destination = mutation.change(PathRole::Destination)?;
            let origin = self
                .files
                .get(&source.path)
                .ok_or_else(|| anyhow::anyhow!("move source has no virtual file state"))?
                .origin
                .clone();
            Some((source.path.clone(), destination.path.clone(), origin))
        } else {
            None
        };
        for change in mutation.changes {
            let file = self.file_mut(&change.path)?;
            if file.logical_before.is_none() {
                file.logical_before = Some(change.before);
                file.first_order = order;
            }
            file.current = change.after;
            if moved.is_none() && file.current == FileState::Missing {
                file.origin = None;
            }
        }
        if let Some((source, destination, origin)) = moved {
            self.file_mut(&source)?.origin = None;
            self.file_mut(&destination)?.origin = origin;
        }
        Ok(())
    }
    fn file_mut(&mut self, path: &Path) -> anyhow::Result<&mut VirtualFile> {
        self.files
            .get_mut(path)
            .ok_or_else(|| anyhow::anyhow!("planned path has no virtual file state"))
    }
}
fn require_vacant_destination(path: &Path, missing: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        missing,
        PathContext::new(
            "Relative move destination already exists; use an absolute path to overwrite it",
            path,
        )
    );
    Ok(())
}
