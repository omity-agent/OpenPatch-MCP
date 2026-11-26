mod explanation;
mod labels;
mod render;
mod schema;
use super::OperationError;
use super::model::{OperationId, OperationKind};
use error_stack::Report;
use explanation::Diagnostic;
use rmcp::schemars::JsonSchema;
use schema::{remove_integer_format, require_failure_fields, require_success_fields};
use sonic_rs::Serialize;
use std::path::{Path, PathBuf};
pub(crate) const INTERNAL_FAILURE: &str =
    "An internal operation error occurred; see server diagnostics.";
pub(crate) type PatchToolOutput = OperationOutput;
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    rename = "PatchToolOutput",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub(crate) struct OperationOutput {
    succeeded: bool,
    successes: Vec<Success>,
    failures: Vec<Failure>,
    #[serde(skip)]
    #[schemars(skip)]
    runtime_errors: Option<Report<[OperationError]>>,
}
impl Default for OperationOutput {
    fn default() -> Self {
        Self {
            succeeded: true,
            successes: Vec::new(),
            failures: Vec::new(),
            runtime_errors: None,
        }
    }
}
impl OperationOutput {
    pub(super) fn failed(report: Report<OperationError>) -> Self {
        let mut output = Self::default();
        output.fail(FailureScope::Batch, report);
        output
    }
    pub(super) fn push_success(&mut self, success: Success) {
        self.successes.push(success);
    }
    pub(super) fn fail(&mut self, scope: FailureScope, report: Report<OperationError>) {
        self.succeeded = false;
        if matches!(report.current_context(), &OperationError::Runtime(_)) {
            let scoped = match scope {
                FailureScope::Batch => report,
                FailureScope::File(kind, path) => {
                    report.attach(format!("{} {}", kind.tag(), path.display()))
                }
                FailureScope::Undo(id) => report.attach(format!("undo target: {id}")),
            };
            if let Some(errors) = self.runtime_errors.as_mut() {
                errors.push(scoped);
            } else {
                self.runtime_errors = Some(scoped.expand());
            }
        } else {
            self.failures
                .push(Failure::new(scope, Diagnostic::from_report(report)));
        }
    }
    pub(super) fn finish(mut self) -> Self {
        if self.runtime_errors.is_some() && self.has_tool_output() {
            self.failures.push(Failure::new(
                FailureScope::Batch,
                Diagnostic::summary(INTERNAL_FAILURE),
            ));
        }
        let labels = labels::PathLabels::new(&self);
        for success in &mut self.successes {
            success.path = labels.display(Path::new(&success.path));
        }
        for failure in &mut self.failures {
            if let Some(operation) = failure.operation.as_mut() {
                operation.path = labels.display(Path::new(&operation.path));
            }
            failure.reason.finish(&labels);
        }
        self
    }
    pub(crate) const fn succeeded(&self) -> bool {
        self.succeeded
    }
    pub(crate) fn render(&self) -> String {
        render::operations(self)
    }
    pub(crate) fn structured(&self) -> sonic_rs::Result<sonic_rs::Value> {
        sonic_rs::to_value(self)
    }
    pub(crate) const fn runtime_errors(&self) -> Option<&Report<[OperationError]>> {
        self.runtime_errors.as_ref()
    }
    pub(crate) const fn has_tool_output(&self) -> bool {
        !self.successes.is_empty() || !self.failures.is_empty()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "FileStatistics", deny_unknown_fields)]
pub(super) struct FileStats {
    #[serde(rename = "lineCount")]
    # [schemars (rename = "lineCount" , transform = remove_integer_format)]
    line_count: usize,
    #[serde(rename = "characterCount")]
    # [schemars (rename = "characterCount" , transform = remove_integer_format)]
    character_count: usize,
}
impl FileStats {
    pub(super) fn from_contents(contents: &str) -> Self {
        Self {
            line_count: crate::text::line_count(contents),
            character_count: crate::text::character_count(contents),
        }
    }
}
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
# [schemars (rename = "SuccessfulOperation" , rename_all = "camelCase" , deny_unknown_fields , transform = require_success_fields)]
pub(super) struct Success {
    kind: OperationKind,
    path: String,
    before: Option<FileStats>,
    after: Option<FileStats>,
    # [schemars (regex (pattern = super :: model :: ID_PATTERN))]
    id: String,
    # [schemars (regex (pattern = super :: model :: ID_PATTERN))]
    undo_of: Option<String>,
}
impl Success {
    pub(super) fn new(
        kind: OperationKind,
        id: OperationId,
        undo_of: Option<OperationId>,
        path: PathBuf,
        before: Option<FileStats>,
        after: Option<FileStats>,
    ) -> Self {
        Self {
            kind,
            path: display_path(path),
            before,
            after,
            id: id.to_string(),
            undo_of: undo_of.map(|value| value.to_string()),
        }
    }
}
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
# [schemars (rename = "OperationFailure" , rename_all = "camelCase" , deny_unknown_fields , transform = require_failure_fields)]
struct Failure {
    operation: Option<FailedOperation>,
    undo_id: Option<String>,
    #[schemars(with = "String")]
    reason: Diagnostic,
}
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "FailedOperation", deny_unknown_fields)]
struct FailedOperation {
    kind: OperationKind,
    path: String,
}
impl Failure {
    fn new(scope: FailureScope, reason: Diagnostic) -> Self {
        let (operation, undo_id) = match scope {
            FailureScope::Batch => (None, None),
            FailureScope::File(kind, path) => (
                Some(FailedOperation {
                    kind,
                    path: display_path(path),
                }),
                None,
            ),
            FailureScope::Undo(id) => (None, Some(id)),
        };
        Self {
            operation,
            undo_id,
            reason,
        }
    }
}
pub(super) enum FailureScope {
    Batch,
    File(OperationKind, PathBuf),
    Undo(String),
}
fn display_path(path: PathBuf) -> String {
    path.into_os_string().to_string_lossy().into_owned()
}
