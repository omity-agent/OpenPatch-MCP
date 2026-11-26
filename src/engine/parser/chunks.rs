use super::{
    CHANGE_CONTEXT_MARKER, ChunkEndings, ChunkLines, EMPTY_CHANGE_CONTEXT_MARKER, EOF_MARKER,
    EndingSource, ParseFailure, ParseResult, UpdateChunk, hunks::is_file_marker,
};
use crate::text::TextLine;
use error_stack::Report;
pub(super) fn parse_chunk(
    lines: &[TextLine<'_>],
    start_index: usize,
    first_chunk: bool,
    line_offset: usize,
) -> ParseResult<(UpdateChunk, usize)> {
    let patch_line = line_offset + start_index + 1;
    let first = lines
        .get(start_index)
        .ok_or_else(|| Report::new(ParseFailure::hunk(patch_line, "expected update chunk")))?;
    let header = first.content.trim_end();
    let (change_context, mut index) = if header == EMPTY_CHANGE_CONTEXT_MARKER {
        (None, start_index + 1)
    } else if let Some(context) = first.source.strip_prefix(CHANGE_CONTEXT_MARKER) {
        (Some(context.to_owned()), start_index + 1)
    } else if first_chunk {
        (None, start_index)
    } else {
        return Err(ParseFailure::hunk(patch_line, "expected '@@' change marker").into());
    };
    let mut old_lines = ChunkLines::new();
    let mut new_lines = ChunkLines::new();
    let mut old_endings = ChunkEndings::new();
    let mut new_endings = ChunkEndings::new();
    let mut is_end_of_file = false;
    while let Some(line) = lines
        .get(index)
        .filter(|_| index + 1 < lines.len())
        .copied()
    {
        let marker = line.content.trim_end();
        if is_file_marker(marker)
            || marker == EMPTY_CHANGE_CONTEXT_MARKER
            || marker.starts_with(CHANGE_CONTEXT_MARKER)
        {
            break;
        }
        index += 1;
        if marker == EOF_MARKER {
            is_end_of_file = true;
            break;
        } else if let Some(content) = line.content.strip_prefix('-') {
            old_lines.push(content.to_owned());
            old_endings.push(EndingSource::Input(line.ending));
        } else if let Some(content) = line.content.strip_prefix('+') {
            new_lines.push(content.to_owned());
            new_endings.push(EndingSource::Input(line.ending));
        } else if let Some(content) = line
            .content
            .strip_prefix(' ')
            .or_else(|| line.content.is_empty().then_some(""))
        {
            old_endings.push(EndingSource::Original {
                line: new_lines.len(),
                input: line.ending,
            });
            new_endings.push(EndingSource::Original {
                line: old_lines.len(),
                input: line.ending,
            });
            old_lines.push(content.to_owned());
            new_lines.push(content.to_owned());
        } else {
            return Err(
                ParseFailure::hunk(line_offset + index, "expected change line prefix").into(),
            );
        }
    }
    if old_lines.is_empty() && new_lines.is_empty() {
        return Err(ParseFailure::hunk(patch_line, "update chunk has no changes").into());
    }
    if is_end_of_file {
        while lines
            .get(index)
            .is_some_and(|line| line.content.trim_end().is_empty())
        {
            index += 1;
        }
    }
    Ok((
        UpdateChunk {
            patch_line: Some(patch_line),
            change_context,
            old_lines,
            new_lines,
            old_endings,
            new_endings,
            is_end_of_file,
        },
        index,
    ))
}
