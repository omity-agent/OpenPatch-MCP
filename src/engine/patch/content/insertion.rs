use super::{matching::ChunkPlan, replacements::Replacement};
use crate::{parser::UpdateChunk, seek_sequence::LineSearchIndex};
pub(super) fn plan<'chunk>(
    original_lines: &[&str],
    search_index: &LineSearchIndex<'_, '_>,
    chunk: &'chunk UpdateChunk,
    remaining_chunks: &'chunk [UpdateChunk],
    line_index: usize,
) -> anyhow::Result<ChunkPlan<'chunk>> {
    let insertion_index = original_lines.len();
    let new_lines = chunk.new_lines.as_slice();
    let insertion_run = remaining_chunks
        .iter()
        .take_while(|candidate| candidate.old_lines.is_empty());
    let inserted_line_count = insertion_run
        .clone()
        .try_fold(0_usize, |count, candidate| {
            count
                .checked_add(candidate.new_lines.len())
                .ok_or_else(|| anyhow::anyhow!("inserted line count overflowed"))
        })?;
    let inserted_pattern: Vec<_> = insertion_run
        .flat_map(|candidate| {
            crate::parser::search_lines(&candidate.new_lines, &candidate.new_endings)
        })
        .collect();
    let already_inserted = insertion_index
        .checked_sub(inserted_line_count)
        .filter(|start| *start >= line_index)
        .filter(|start| {
            search_index
                .seek_exact(&inserted_pattern, *start, true)
                .is_some_and(|found| found.start == *start && found.length == inserted_line_count)
        });
    Ok(already_inserted.map_or_else(
        || ChunkPlan {
            forward: Some(Replacement::new(
                insertion_index,
                0,
                &[],
                new_lines,
                &chunk.new_endings,
            )),
            reverse: None,
            next_line_index: insertion_index,
        },
        |start| ChunkPlan {
            forward: None,
            reverse: Some(Replacement::new(
                start,
                new_lines.len(),
                new_lines,
                chunk.old_lines.as_slice(),
                &chunk.old_endings,
            )),
            next_line_index: start + new_lines.len(),
        },
    ))
}
