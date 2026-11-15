use crate::{
    parser::EndingSource,
    seek_sequence::LineSearchIndex,
    text::{Sequence, TextLine, policy::EditLineEndings},
};
pub(super) struct Replacement<'new> {
    start: usize,
    removed: usize,
    matched_lines: &'new [String],
    lines: &'new [String],
    endings: &'new [EndingSource],
}
impl<'new> Replacement<'new> {
    pub(super) const fn new(
        start: usize,
        removed: usize,
        matched_lines: &'new [String],
        lines: &'new [String],
        endings: &'new [EndingSource],
    ) -> Self {
        Self {
            start,
            removed,
            matched_lines,
            lines,
            endings,
        }
    }
}
pub(super) fn apply_replacements(
    original_contents: &str,
    lines: &[TextLine<'_>],
    replacements: &[Replacement<'_>],
    policy: EditLineEndings,
    search_index: &LineSearchIndex<'_, '_>,
) -> String {
    let mut result = String::with_capacity(original_contents.len());
    let mut source_index = 0;
    let mut pending_ending = None;
    for replacement in replacements {
        assert!(
            source_index <= replacement.start,
            "replacement ranges must be ordered and in bounds"
        );
        append_original(
            &mut result,
            &lines[source_index..replacement.start],
            policy,
            &mut pending_ending,
        );
        let positions = super::origins::locate(
            replacement.matched_lines,
            lines,
            search_index,
            replacement.start,
            replacement.removed,
        );
        let mut original_offset = 0;
        for (content, source) in replacement.lines.iter().zip(replacement.endings) {
            if let &EndingSource::Original { line, input: _ } = source {
                original_offset = line;
            }
            let position = positions
                .get(original_offset)
                .or_else(|| positions.last())
                .copied()
                .unwrap_or_else(|| replacement.start.saturating_sub(1));
            let original_ending = neighboring_ending(lines, position);
            let selected = match (policy, *source) {
                (EditLineEndings::Preserve, EndingSource::Input(Some(ending))) => ending,
                _ => original_ending,
            };
            append_line(
                &mut result,
                content,
                policy.forced_sequence().unwrap_or(selected),
                &mut pending_ending,
            );
            original_offset += 1;
        }
        let Some(next_index) = replacement.start.checked_add(replacement.removed) else {
            panic!("replacement ranges must be ordered and in bounds");
        };
        source_index = next_index;
    }
    append_original(
        &mut result,
        &lines[source_index..],
        policy,
        &mut pending_ending,
    );
    if lines.last().is_some_and(|line| line.ending.is_some())
        && let Some(ending) = pending_ending
    {
        result.push_str(ending.as_str());
    }
    result
}
fn neighboring_ending(lines: &[TextLine<'_>], position: usize) -> Sequence {
    lines
        .get(position)
        .or_else(|| lines.last())
        .and_then(|line| line.ending)
        .or_else(|| lines.get(position.saturating_sub(1))?.ending)
        .unwrap_or(Sequence::Lf)
}
fn append_original(
    result: &mut String,
    lines: &[TextLine<'_>],
    policy: EditLineEndings,
    pending_ending: &mut Option<Sequence>,
) {
    for line in lines {
        append_line(
            result,
            line.content,
            policy
                .forced_sequence()
                .or(line.ending)
                .or(*pending_ending)
                .unwrap_or(Sequence::Lf),
            pending_ending,
        );
    }
}
fn append_line(
    result: &mut String,
    content: &str,
    ending: Sequence,
    pending_ending: &mut Option<Sequence>,
) {
    if let Some(previous) = *pending_ending {
        result.push_str(previous.as_str());
    }
    result.push_str(content);
    *pending_ending = Some(ending);
}
