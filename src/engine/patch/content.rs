use crate::{
    operation::OperationError,
    parser::UpdateChunk,
    seek_sequence,
    text::{TextLine, policy::EditLineEndings},
};
use error_stack::Report;
use replacements::{Replacement, apply_replacements};
use smallvec::SmallVec;
pub(super) mod diagnostic;
mod insertion;
mod matching;
mod replacements;
mod verified;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MatchMode {
    Tolerant,
    Verified,
}
pub(super) struct DerivedContents {
    pub(super) before_contents: DerivedText,
    pub(super) contents: DerivedText,
    pub(super) applied_chunks: usize,
    pub(super) errors: Vec<Report<OperationError>>,
}
#[derive(Debug, PartialEq, Eq)]
pub(super) enum DerivedText {
    Original,
    Modified(String),
}
pub(super) fn derive_new_contents(
    original_contents: &str,
    chunks: &[UpdateChunk],
    policy: EditLineEndings,
    mode: MatchMode,
) -> DerivedContents {
    let original_lines: Vec<_> = crate::text::lines(original_contents).collect();
    let source_lines: Vec<_> = original_lines.iter().map(|line| line.source).collect();
    let search_index = seek_sequence::LineSearchIndex::new(&source_lines);
    let plan = compute_replacements(&source_lines, chunks, &search_index, mode);
    let before_contents = render_contents(
        original_contents,
        &original_lines,
        &plan.reverse_replacements,
        EditLineEndings::Preserve,
    );
    let contents = render_contents(
        original_contents,
        &original_lines,
        &plan.forward_replacements,
        policy,
    );
    DerivedContents {
        before_contents,
        contents,
        applied_chunks: plan.applied_chunks,
        errors: plan.errors,
    }
}
struct ReplacementPlan<'chunk> {
    forward_replacements: SmallVec<[Replacement<'chunk>; 4]>,
    reverse_replacements: SmallVec<[Replacement<'chunk>; 4]>,
    applied_chunks: usize,
    errors: Vec<Report<OperationError>>,
}
fn compute_replacements<'chunk>(
    original_lines: &[&str],
    chunks: &'chunk [UpdateChunk],
    search_index: &seek_sequence::LineSearchIndex<'_, '_>,
    mode: MatchMode,
) -> ReplacementPlan<'chunk> {
    let mut forward_replacements = SmallVec::with_capacity(chunks.len());
    let mut reverse_replacements = SmallVec::with_capacity(chunks.len());
    let mut errors = Vec::new();
    let mut applied_chunks = 0;
    let mut line_index = 0;
    let mut remaining = chunks;
    while let Some((chunk, later)) = remaining.split_first() {
        let plan = match mode {
            MatchMode::Tolerant => {
                matching::plan_chunk(original_lines, search_index, chunk, remaining, line_index)
            }
            MatchMode::Verified => {
                verified::plan_chunk(original_lines, search_index, chunk, line_index)
            }
        };
        match plan {
            Ok(chunk_plan) => {
                if let Some(replacement) = chunk_plan.forward {
                    forward_replacements.push(replacement);
                }
                if let Some(replacement) = chunk_plan.reverse {
                    reverse_replacements.push(replacement);
                }
                line_index = chunk_plan.next_line_index;
                applied_chunks += 1;
            }
            Err(error) => {
                errors.push(
                    error
                        .attach(diagnostic::ChunkPosition {
                            number: chunks.len() - later.len(),
                            patch_line: chunk.patch_line,
                        })
                        .change_context(OperationError::Chunk),
                );
                if mode == MatchMode::Verified {
                    forward_replacements.clear();
                    reverse_replacements.clear();
                    applied_chunks = 0;
                    break;
                }
            }
        }
        remaining = later;
    }
    ReplacementPlan {
        forward_replacements,
        reverse_replacements,
        applied_chunks,
        errors,
    }
}
fn render_contents(
    original_contents: &str,
    lines: &[TextLine<'_>],
    replacements: &[Replacement<'_>],
    policy: EditLineEndings,
) -> DerivedText {
    if replacements.is_empty() {
        return DerivedText::Original;
    }
    DerivedText::Modified(apply_replacements(
        original_contents,
        lines,
        replacements,
        policy,
    ))
}
