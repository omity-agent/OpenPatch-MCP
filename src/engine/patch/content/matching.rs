use super::{
    diagnostic::{ChunkError, ChunkResult, unmatched},
    replacements::Replacement,
};
use crate::{
    parser::UpdateChunk,
    seek_sequence::{LineSearchIndex, SequenceMatch},
};
use error_stack::ResultExt as _;
pub(super) struct ChunkPlan<'chunk> {
    pub(super) forward: Option<Replacement<'chunk>>,
    pub(super) reverse: Option<Replacement<'chunk>>,
    pub(super) next_line_index: usize,
}
pub(super) fn plan_chunk<'chunk>(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    chunk: &'chunk UpdateChunk,
    remaining_chunks: &'chunk [UpdateChunk],
    line_index: usize,
) -> ChunkResult<ChunkPlan<'chunk>> {
    let search_start = match chunk.change_context.as_ref() {
        Some(context) => seek_context(original_lines, search_index, context, line_index)?,
        None => line_index,
    };
    if chunk.old_lines.is_empty() {
        return super::insertion::plan(
            original_lines,
            search_index,
            chunk,
            remaining_chunks,
            search_start,
        );
    }
    let old_lines = chunk.old_lines.as_slice();
    let new_lines = chunk.new_lines.as_slice();
    let old_pattern = crate::parser::search_lines(old_lines, &chunk.old_endings);
    let new_pattern = crate::parser::search_lines(new_lines, &chunk.new_endings);
    let exact = |pattern: &[String], context| {
        search_index
            .seek_exact_content(pattern, search_start, chunk.is_end_of_file)
            .change_context(context)
    };
    let tolerant = |pattern: &[String]| {
        search_index
            .seek_tolerant(pattern, search_start, chunk.is_end_of_file)
            .change_context(ChunkError::ExpectedLines)
    };
    if let Some(sequence_match) = exact(&old_pattern, ChunkError::ExpectedLines)? {
        return Ok(forward_plan(sequence_match, old_lines, new_lines, chunk));
    }
    if !new_lines.is_empty()
        && let Some(sequence_match) = exact(&new_pattern, ChunkError::AppliedLines)?
    {
        return Ok(reverse_plan(sequence_match, old_lines, new_lines, chunk));
    }
    let (fallback_old, fallback_new) = without_logical_trailing_empty(old_lines, new_lines);
    let fallback_old_pattern = old_pattern.get(..fallback_old.len()).unwrap();
    let fallback_new_pattern = new_pattern.get(..fallback_new.len()).unwrap();
    if fallback_old.len() != old_lines.len() {
        if let Some(sequence_match) = exact(fallback_old_pattern, ChunkError::ExpectedLines)? {
            return Ok(forward_plan(
                sequence_match,
                fallback_old,
                fallback_new,
                chunk,
            ));
        }
        if !fallback_new.is_empty()
            && let Some(sequence_match) = exact(fallback_new_pattern, ChunkError::AppliedLines)?
        {
            return Ok(reverse_plan(
                sequence_match,
                fallback_old,
                fallback_new,
                chunk,
            ));
        }
    }
    if let Some(sequence_match) = tolerant(&old_pattern)? {
        return Ok(forward_plan(sequence_match, old_lines, new_lines, chunk));
    }
    if fallback_old.len() != old_lines.len()
        && let Some(sequence_match) = tolerant(fallback_old_pattern)?
    {
        return Ok(forward_plan(
            sequence_match,
            fallback_old,
            fallback_new,
            chunk,
        ));
    }
    if fallback_new.is_empty() {
        let insertion_index = if chunk.is_end_of_file {
            original_lines.len()
        } else {
            search_start
        };
        return Ok(ChunkPlan {
            forward: None,
            reverse: Some(Replacement::new(
                SequenceMatch::contiguous(insertion_index, insertion_index),
                &[],
                fallback_old,
                &chunk.old_endings,
            )),
            next_line_index: insertion_index,
        });
    }
    Err(unmatched(
        ChunkError::ExpectedLines,
        original_lines,
        search_index,
        fallback_old,
    ))
}
pub(super) fn forward_plan<'chunk>(
    sequence_match: SequenceMatch,
    old_lines: &'chunk [String],
    new_lines: &'chunk [String],
    chunk: &'chunk UpdateChunk,
) -> ChunkPlan<'chunk> {
    ChunkPlan {
        forward: Some(Replacement::new(
            sequence_match,
            old_lines,
            new_lines,
            &chunk.new_endings,
        )),
        reverse: None,
        next_line_index: sequence_match.end,
    }
}
fn reverse_plan<'chunk>(
    sequence_match: SequenceMatch,
    old_lines: &'chunk [String],
    new_lines: &'chunk [String],
    chunk: &'chunk UpdateChunk,
) -> ChunkPlan<'chunk> {
    ChunkPlan {
        forward: None,
        reverse: Some(Replacement::new(
            sequence_match,
            new_lines,
            old_lines,
            &chunk.old_endings,
        )),
        next_line_index: sequence_match.end,
    }
}
fn seek_context(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    context: &String,
    line_index: usize,
) -> ChunkResult<usize> {
    let pattern = core::slice::from_ref(context);
    if let Some(sequence_match) = search_index
        .seek(pattern, line_index, false)
        .change_context(ChunkError::Context)?
    {
        return Ok(sequence_match.end);
    }
    Err(unmatched(
        ChunkError::Context,
        original_lines,
        search_index,
        pattern,
    ))
}
fn without_logical_trailing_empty<'chunk>(
    old_lines: &'chunk [String],
    new_lines: &'chunk [String],
) -> (&'chunk [String], &'chunk [String]) {
    let Some((last_old, old_prefix)) = old_lines.split_last() else {
        return (old_lines, new_lines);
    };
    if !last_old.is_empty() {
        return (old_lines, new_lines);
    }
    let adjusted_new = new_lines
        .strip_suffix(&[String::new()])
        .unwrap_or(new_lines);
    (old_prefix, adjusted_new)
}
