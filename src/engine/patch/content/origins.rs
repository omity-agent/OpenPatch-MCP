use crate::{seek_sequence::LineSearchIndex, text::TextLine};
use smallvec::SmallVec;

pub(super) fn locate(
    expected: &[String],
    actual: &[TextLine<'_>],
    search_index: &LineSearchIndex<'_, '_>,
    start: usize,
    removed: usize,
) -> SmallVec<[usize; 4]> {
    let end = start
        .checked_add(removed)
        .unwrap_or_else(|| panic!("matched source range must fit usize"));
    assert!(
        end <= actual.len(),
        "matched source range must be in bounds"
    );
    let mut cursor = start;
    expected
        .iter()
        .map(|pattern| {
            if cursor < end && actual[cursor].content == pattern {
                let position = cursor;
                cursor += 1;
                return position;
            }
            if !pattern.trim().is_empty()
                && let Some(found) = search_index
                    .seek(core::slice::from_ref(pattern), cursor, false)
                    .filter(|found| found.start + found.length <= end)
            {
                cursor = found.start + found.length;
                return found.start;
            }
            cursor.min(end.saturating_sub(1))
        })
        .collect()
}
