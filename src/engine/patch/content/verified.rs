use super::{
    diagnostic::{ChunkError, ChunkResult, unmatched},
    matching::{ChunkPlan, forward_plan},
};
use crate::{
    parser::UpdateChunk,
    seek_sequence::{LineSearchIndex, SequenceMatch},
};
use error_stack::ResultExt as _;
pub(super) fn plan_chunk<'chunk>(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    chunk: &'chunk UpdateChunk,
    line_index: usize,
) -> ChunkResult<ChunkPlan<'chunk>> {
    let context = chunk.change_context.as_ref();
    if context.is_none_or(|line| line.trim().is_empty())
        && chunk.old_lines.iter().all(|line| line.trim().is_empty())
    {
        return Err(ChunkError::Unverifiable.into());
    }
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
    subject: &'static str,
) -> ChunkResult<SequenceMatch> {
    let context = ChunkError::Exact(subject);
    if let Some(found) = search_index
        .seek_exact(pattern, start, eof)
        .change_context(context)?
    {
        return Ok(found);
    }
    Err(unmatched(context, original_lines, search_index, pattern))
}
