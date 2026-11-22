use super::{
    diagnostic::match_failure_reason,
    matching::{ChunkPlan, forward_plan},
};
use crate::{
    parser::UpdateChunk,
    seek_sequence::{LineSearchIndex, SequenceMatch, UniqueMatchError},
};
pub(super) fn plan_chunk<'chunk>(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    chunk: &'chunk UpdateChunk,
    remaining: &'chunk [UpdateChunk],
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
        found.start + found.length
    } else {
        line_index
    };
    if chunk.old_lines.is_empty() {
        let plan =
            super::insertion::plan(original_lines, search_index, chunk, remaining, search_start)?;
        anyhow::ensure!(
            plan.reverse.is_none(),
            "Relative patch cannot verify an insertion that is already present"
        );
        return Ok(plan);
    }
    let found = require_match(
        original_lines,
        search_index,
        &chunk.old_lines,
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
    match search_index.seek_unique(pattern, start, eof) {
        Ok(found) => Ok(found),
        Err(UniqueMatchError::Missing) => anyhow::bail!(match_failure_reason(
            &format!("Relative patch could not find an exact match for {subject}"),
            original_lines,
            search_index,
            pattern,
        )),
        Err(UniqueMatchError::Ambiguous) => {
            anyhow::bail!("Relative patch found multiple exact matches for {subject}; add context")
        }
    }
}
