use crate::{
    parser::EndingSource,
    seek_sequence::SequenceMatch,
    text::{Sequence, TextLine, policy::EditLineEndings},
};
use smallvec::SmallVec;
pub(super) struct Replacement<'new> {
    matched: SequenceMatch,
    matched_lines: &'new [String],
    lines: &'new [String],
    endings: &'new [EndingSource],
}
impl<'new> Replacement<'new> {
    pub(super) const fn new(
        matched: SequenceMatch,
        matched_lines: &'new [String],
        lines: &'new [String],
        endings: &'new [EndingSource],
    ) -> Self {
        Self {
            matched,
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
) -> String {
    let mut result = String::with_capacity(original_contents.len());
    let mut unprocessed = lines;
    let mut source_index = 0;
    let mut pending_ending = None;
    for replacement in replacements {
        let matched = replacement.matched;
        let (untouched, from_match) = unprocessed.split_at(matched.start - source_index);
        let (actual, remainder) = from_match.split_at(matched.end - matched.start);
        append_original(&mut result, untouched, policy, &mut pending_ending);
        let positions = matched_positions(replacement.matched_lines, actual, matched);
        let mut original_offset = 0;
        for (content, source) in replacement.lines.iter().zip(replacement.endings) {
            if let &EndingSource::Original { line, input: _ } = source {
                original_offset = line;
            }
            let position = positions
                .get(original_offset)
                .or_else(|| positions.last())
                .copied()
                .unwrap_or_else(|| matched.start.saturating_sub(1));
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
        unprocessed = remainder;
        source_index = matched.end;
    }
    append_original(&mut result, unprocessed, policy, &mut pending_ending);
    if lines.last().is_some_and(|line| line.ending.is_some())
        && let Some(ending) = pending_ending
    {
        result.push_str(ending.as_str());
    }
    result
}
fn matched_positions(
    expected: &[String],
    actual: &[TextLine<'_>],
    matched: SequenceMatch,
) -> SmallVec<[usize; 4]> {
    let mut remaining = matched.range().zip(actual).peekable();
    let retains = matched.line_filter();
    let last_position = matched.end.saturating_sub(1);
    expected
        .iter()
        .map(|pattern| {
            if retains(pattern) {
                return remaining
                    .find(|&(_, line)| retains(line.content))
                    .unwrap()
                    .0;
            }
            if let Some((position, _)) = remaining.next_if(|&(_, line)| !retains(line.content)) {
                return position;
            }
            remaining
                .peek()
                .map_or(last_position, |&(position, _)| position)
        })
        .collect()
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
