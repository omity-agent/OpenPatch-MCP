use crate::seek_sequence::LineSearchIndex;
use core::fmt;
use error_stack::Report;
pub(super) type ChunkResult<T> = Result<T, Report<ChunkError>>;
#[derive(Debug, Clone, Copy, thiserror::Error)]
pub(crate) enum ChunkError {
    #[error("Relative patch requires non-blank old lines or an @@ context to verify the source")]
    Unverifiable,
    #[error(
        "Relative patch could not find a unique exact match for {0}; line endings must also match"
    )]
    Exact(&'static str),
    #[error("Failed to find context")]
    Context,
    #[error("Failed to find expected lines")]
    ExpectedLines,
    #[error("Failed to identify already applied lines")]
    AppliedLines,
}
#[derive(Debug)]
pub(crate) struct ChunkPosition {
    pub(super) number: usize,
    pub(super) patch_line: Option<usize>,
}
impl fmt::Display for ChunkPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "chunk {}", self.number)?;
        if let Some(line) = self.patch_line {
            write!(f, " (patch line {line})")?;
        }
        Ok(())
    }
}
#[derive(Debug)]
pub(crate) struct ClosestMatch(String);
impl fmt::Display for ClosestMatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Closest match:\n{}", self.0)
    }
}
#[track_caller]
pub(super) fn unmatched(
    context: ChunkError,
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    pattern: &[String],
) -> Report<ChunkError> {
    let report = Report::new(context);
    let Some(closest) = search_index.closest(pattern) else {
        return report;
    };
    let context_start = closest.start.saturating_sub(1);
    let context_end = closest.end + usize::from(closest.end < original_lines.len());
    let target_fragment = original_lines
        .iter()
        .take(context_end)
        .skip(context_start)
        .enumerate()
        .map(|(offset, line)| {
            format!(
                "{}: {}",
                context_start + offset + 1,
                line.trim_end_matches(['\r', '\n'])
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    report.attach(closest_match(&target_fragment))
}
fn closest_match(target_fragment: &str) -> ClosestMatch {
    let longest_run = target_fragment
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence_length = (longest_run + 1).max(3);
    let fence = "`".repeat(fence_length);
    ClosestMatch(format!("{fence}\n{target_fragment}\n{fence}"))
}
