use super::{
    diagnostic::{ChunkError, ChunkResult},
    matching::ChunkPlan,
    replacements::Replacement,
};
use crate::{
    parser::UpdateChunk,
    seek_sequence::{LineSearchIndex, SequenceMatch},
};
use error_stack::ResultExt as _;
pub(super) fn plan<'chunk>(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    chunk: &'chunk UpdateChunk,
    remaining_chunks: &'chunk [UpdateChunk],
    line_index: usize,
) -> ChunkResult<ChunkPlan<'chunk>> {
    let insertion_index = original_lines.len();
    let new_lines = chunk.new_lines.as_slice();
    let insertion_run = remaining_chunks
        .iter()
        .take_while(|candidate| candidate.old_lines.is_empty());
    let inserted_pattern: Vec<_> = insertion_run
        .flat_map(|candidate| {
            crate::parser::search_lines(&candidate.new_lines, &candidate.new_endings)
        })
        .collect();
    let already_inserted = if let Some(start) = insertion_index
        .checked_sub(inserted_pattern.len())
        .filter(|start| *start >= line_index)
    {
        search_index
            .seek_exact_content(&inserted_pattern, start, true)
            .change_context(ChunkError::AppliedLines)?
    } else {
        None
    };
    Ok(already_inserted.map_or_else(
        || ChunkPlan {
            forward: Some(Replacement::new(
                SequenceMatch::contiguous(insertion_index, insertion_index),
                &[],
                new_lines,
                &chunk.new_endings,
            )),
            reverse: None,
            next_line_index: insertion_index,
        },
        |matched| {
            let next_line_index = matched.start + new_lines.len();
            ChunkPlan {
                forward: None,
                reverse: Some(Replacement::new(
                    SequenceMatch::contiguous(matched.start, next_line_index),
                    new_lines,
                    &[],
                    &chunk.old_endings,
                )),
                next_line_index,
            }
        },
    ))
}
