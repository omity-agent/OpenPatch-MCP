use super::{
    diagnostic::match_failure_reason,
    matching::{ChunkPlan, forward_plan},
};
use crate::{
    parser::UpdateChunk,
    seek_sequence::{LineSearchIndex, SequenceMatch},
};
pub(super) fn plan_chunk<'chunk>(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    chunk: &'chunk UpdateChunk,
    line_index: usize,
) -> anyhow::Result<ChunkPlan<'chunk>> {
    let context = chunk.change_context.as_ref();
    anyhow::ensure!(
        context.is_some_and(|line| !line.trim().is_empty())
            || chunk.old_lines.iter().any(|line| !line.trim().is_empty()),
        "Relative patch requires non-blank old lines or an @@ context to verify the source"
    );
    let search_start = if let Some(line) = context {
        let found = require_match(
            original_lines,
            search_index,
            core::slice::from_ref(line),
            line_index,
            false,
            "@@ context",
        )?;
        found.end
    } else {
        line_index
    };
    let old_pattern = crate::parser::search_lines(&chunk.old_lines, &chunk.old_endings);
    let found = require_match(
        original_lines,
        search_index,
        &old_pattern,
        search_start,
        chunk.is_end_of_file,
        "expected old lines",
    )?;
    Ok(forward_plan(
        found,
        &chunk.old_lines,
        &chunk.new_lines,
        chunk,
    ))
}
fn require_match(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    pattern: &[String],
    start: usize,
    eof: bool,
    subject: &str,
) -> anyhow::Result<SequenceMatch> {
    if let Some(found) = search_index.seek_exact(pattern, start, eof)? {
        return Ok(found);
    }
    anyhow::bail!(match_failure_reason(
        &format!(
            "Relative patch could not find an exact match for {subject}; line endings must also match"
        ),
        original_lines,
        search_index,
        pattern,
    ))
}
