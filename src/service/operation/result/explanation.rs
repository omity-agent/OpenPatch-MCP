use super::labels::PathLabels;
use crate::{
    operation::{OperationError, RelatedPath, apply::MergeError, store::HistoryError},
    parser::ParseFailure,
    patch::{ChunkError, ChunkPosition, ClosestMatch},
    path_expansion::PathExpansionError,
    seek_sequence::{MatchTie, SearchWindow},
};
use error_stack::Report;
use sonic_rs::Serialize;
use std::path::Path;
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub(super) struct Diagnostic {
    pub(super) message: String,
    #[serde(skip)]
    report: Option<Report<OperationError>>,
}
impl Diagnostic {
    pub(super) const fn from_report(report: Report<OperationError>) -> Self {
        Self {
            message: String::new(),
            report: Some(report),
        }
    }
    pub(super) fn summary(message: &str) -> Self {
        Self {
            message: message.to_owned(),
            report: None,
        }
    }
    pub(super) fn paths(&self) -> impl Iterator<Item = &Path> {
        self.report.iter().flat_map(|report| {
            report
                .frames()
                .filter_map(|frame| frame.downcast_ref::<RelatedPath>())
                .map(RelatedPath::path)
        })
    }
    pub(super) fn finish(&mut self, labels: &PathLabels) {
        if let Some(report) = self.report.take() {
            self.message = public_reason(&report, labels);
        }
    }
}
fn public_reason(report: &Report<OperationError>, labels: &PathLabels) -> String {
    let mut parts = vec![report.current_context().to_string()];
    for frame in report.frames() {
        if let Some(path) = frame.downcast_ref::<RelatedPath>() {
            parts.push(labels.display(path.path()));
        }
    }
    let details = [
        display_detail::<ParseFailure>(report),
        display_detail::<PathExpansionError>(report),
        display_detail::<ChunkPosition>(report),
        display_detail::<ChunkError>(report),
        display_detail::<MatchTie>(report),
        display_detail::<SearchWindow>(report),
        display_detail::<MergeError>(report),
        display_detail::<diffy::ApplyError>(report),
        report
            .downcast_ref::<HistoryError>()
            .filter(|error| error.is_undo_rejection())
            .map(ToString::to_string),
    ];
    parts.extend(details.into_iter().flatten());
    let mut reason = parts.join(": ");
    if let Some(closest) = report.downcast_ref::<ClosestMatch>() {
        reason.push('\n');
        reason.push_str(&closest.to_string());
    }
    reason
}
fn display_detail<Detail>(report: &Report<OperationError>) -> Option<String>
where
    Detail: core::fmt::Display + Send + Sync + 'static,
{
    report.downcast_ref::<Detail>().map(ToString::to_string)
}
