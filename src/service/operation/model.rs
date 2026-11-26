use super::{OperationError, OperationResult};
use alloc::sync::Arc;
use core::fmt;
use error_stack::{Report, ResultExt as _};
use rmcp::schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};
use std::path::PathBuf;
pub(crate) const ID_PATTERN: &str = "^oppc-[0-9a-z]{8}$";
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileState {
    Missing,
    Present(
        #[expect(
            clippy::rc_buffer,
            reason = "Retain the owned String allocation instead of copying file-sized buffers into Arc<str>"
        )]
        Arc<String>,
    ),
}
impl FileState {
    pub(crate) fn present(contents: String) -> Self {
        Self::Present(Arc::new(contents))
    }
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "Borrow the shared buffer without cloning its reference count"
    )]
    pub(crate) fn contents(&self) -> Option<&str> {
        match self {
            &Self::Missing => None,
            Self::Present(contents) => Some(contents.as_str()),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OperationId(i64);
impl OperationId {
    pub(super) const LIMIT: i64 = 36_i64.pow(8);
    pub(super) fn random() -> Self {
        Self(rand::random_range(0..Self::LIMIT))
    }
    pub(crate) fn parse(input: &str) -> OperationResult<Self> {
        let suffix = input
            .strip_prefix("oppc-")
            .filter(|suffix| {
                suffix.len() == 8
                    && suffix
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || byte.is_ascii_lowercase())
            })
            .ok_or_else(|| Report::new(OperationError::InvalidId))?;
        Ok(Self(
            i64::from_str_radix(suffix, 36).change_context(OperationError::InvalidId)?,
        ))
    }
    pub(super) fn from_stored(value: i64) -> Result<Self, Report<StoredIdError>> {
        if (0..Self::LIMIT).contains(&value) {
            Ok(Self(value))
        } else {
            Err(StoredIdError(value).into())
        }
    }
    pub(super) const fn value(self) -> i64 {
        self.0
    }
    pub(super) fn list(ids: &[Self]) -> String {
        ids.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}
#[derive(Debug, thiserror::Error)]
#[error("invalid operation ID in operation history: {0}")]
pub(super) struct StoredIdError(i64);
impl fmt::Display for OperationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = radix_fmt::radix_36(self.0).to_string();
        write!(f, "oppc-{digits:0>8}")
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[repr(i64)]
#[serde(rename_all = "UPPERCASE")]
#[schemars(rename = "OutputOperationKind", rename_all = "UPPERCASE")]
pub(crate) enum OperationKind {
    Add = 0,
    Edit = 1,
    Delete = 2,
    Move = 3,
}
impl OperationKind {
    pub(super) const fn tag(self) -> &'static str {
        match self {
            Self::Add => "ADD",
            Self::Edit => "EDIT",
            Self::Delete => "DELETE",
            Self::Move => "MOVE",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i64)]
pub(crate) enum PathRole {
    Single = 0,
    Source = 1,
    Destination = 2,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PathChange {
    pub(super) role: PathRole,
    pub(super) path: PathBuf,
    pub(super) before: FileState,
    pub(super) after: FileState,
}
pub(super) type PathChanges = SmallVec<[PathChange; 2]>;
pub(super) type FileStates = SmallVec<[FileState; 2]>;
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mutation {
    pub(super) kind: OperationKind,
    pub(super) display_path: PathBuf,
    pub(super) changes: PathChanges,
}
impl Mutation {
    pub(crate) fn single(
        kind: OperationKind,
        path: PathBuf,
        before: FileState,
        after: FileState,
    ) -> Self {
        Self {
            kind,
            display_path: path.clone(),
            changes: smallvec![PathChange {
                role: PathRole::Single,
                path,
                before,
                after,
            }],
        }
    }
    pub(crate) fn moved(
        source: PathBuf,
        destination: PathBuf,
        contents: FileState,
        destination_before: FileState,
    ) -> Self {
        Self {
            kind: OperationKind::Move,
            display_path: destination.clone(),
            changes: smallvec![
                PathChange {
                    role: PathRole::Destination,
                    path: destination,
                    before: destination_before,
                    after: contents.clone(),
                },
                PathChange {
                    role: PathRole::Source,
                    path: source,
                    before: contents,
                    after: FileState::Missing,
                },
            ],
        }
    }
    pub(super) fn change(&self, role: PathRole) -> Result<&PathChange, Report<MissingPathRole>> {
        find_change(&self.changes, role)
    }
}
#[derive(Debug, Clone)]
pub(super) struct StoredOperation {
    pub(super) changes: PathChanges,
}
impl StoredOperation {
    pub(super) fn change(&self, role: PathRole) -> Result<&PathChange, Report<MissingPathRole>> {
        find_change(&self.changes, role)
    }
}
#[derive(Debug, thiserror::Error)]
#[error("operation is missing a {0:?} path")]
pub(super) struct MissingPathRole(PathRole);
#[track_caller]
fn find_change(
    changes: &[PathChange],
    role: PathRole,
) -> Result<&PathChange, Report<MissingPathRole>> {
    changes
        .iter()
        .find(|change| change.role == role)
        .ok_or_else(|| Report::new(MissingPathRole(role)))
}
