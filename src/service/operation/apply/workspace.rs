use super::{
    super::{
        OperationError, OperationResult, RelatedPath,
        model::{FileState, FileStates, Mutation, OperationKind, PathRole},
        result::{FailureScope, OperationOutput},
    },
    files,
};
use crate::{
    parser::FileHunk,
    patch::{SnapshotRequest, WorkingDirectory},
    service::RuntimeError,
    text::policy::LineEndingOptions,
};
use error_stack::{Report, ResultExt as _};
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use std::path::{Path, PathBuf};
pub(super) struct PlannedMutation {
    pub(super) mutation: Mutation,
    pub(super) observed: FileStates,
}
pub(super) struct BatchPlan {
    pub(super) mutations: Vec<PlannedMutation>,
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
pub(super) fn plan(
    hunks: Vec<FileHunk>,
    line_endings: LineEndingOptions,
    output: &mut OperationOutput,
) -> Result<BatchPlan, Report<RuntimeError>> {
    let mut workspace = Workspace::default();
    let directory = WorkingDirectory::default();
    for (index, hunk) in hunks.into_iter().enumerate() {
        let hunk_number = || format!("file hunk {}", index + 1);
        let (original_kind, original_path) = crate::patch::hunk_context(&hunk);
        let resolved = match directory.bind_hunk(hunk).attach_with(hunk_number) {
            Ok(resolved) => resolved,
            Err(error) => {
                output.fail(FailureScope::File(original_kind, original_path), error);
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
                for report in planned_hunk.chunk_errors {
                    output.fail(
                        FailureScope::File(OperationKind::Edit, chunk_path.clone()),
                        report,
                    );
                }
                for mutation in planned_hunk.mutations {
                    workspace.record(mutation).attach_with(hunk_number)?;
                }
            }
            Err(error) => output.fail(FailureScope::File(kind, path), error.attach(hunk_number())),
        }
    }
    let mutation_count = workspace.mutation_count;
    let mutations = workspace.finish();
    Ok(BatchPlan {
        eliminated_all: mutation_count != 0 && mutations.is_empty(),
        mutations,
    })
}
impl Workspace {
    fn snapshot(&mut self, path: &Path, request: SnapshotRequest) -> OperationResult<FileState> {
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
                    OperationError::path_access(
                        "Failed to inspect relative move destination",
                        path,
                        error,
                    )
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
    fn record(&mut self, mutation: Mutation) -> Result<(), Report<RuntimeError>> {
        let moving = mutation.kind == OperationKind::Move;
        if self.moving.is_some_and(|previous| previous != moving) {
            self.flush();
        }
        self.moving = Some(moving);
        let order = self.mutation_count;
        self.mutation_count = self
            .mutation_count
            .checked_add(1)
            .ok_or_else(|| Report::new(RuntimeError::Invariant("too many patch operations")))?;
        let moved = if mutation.changes.len() == 2 {
            let invalid_move = RuntimeError::Invariant("planned move has invalid path roles");
            let source = mutation
                .change(PathRole::Source)
                .change_context(invalid_move)
                .attach_with(|| RelatedPath::new(&mutation.display_path))?;
            let destination = mutation
                .change(PathRole::Destination)
                .change_context(RuntimeError::Invariant(
                    "planned move is missing its destination",
                ))
                .attach_with(|| RelatedPath::new(&mutation.display_path))?;
            let origin = self
                .files
                .get(&source.path)
                .ok_or_else(|| {
                    Report::new(RuntimeError::Invariant(
                        "move source has no virtual file state",
                    ))
                    .attach(RelatedPath::new(&source.path))
                })?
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
    fn file_mut(&mut self, path: &Path) -> Result<&mut VirtualFile, Report<RuntimeError>> {
        self.files.get_mut(path).ok_or_else(|| {
            Report::new(RuntimeError::Invariant(
                "planned path has no virtual file state",
            ))
            .attach(RelatedPath::new(path))
        })
    }
}
fn require_vacant_destination(path: &Path, missing: bool) -> OperationResult<()> {
    if missing {
        Ok(())
    } else {
        Err(Report::new(OperationError::OccupiedDestination).attach(RelatedPath::new(path)))
    }
}
