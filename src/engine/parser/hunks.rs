use crate::{
    parser::{
        ADD_FILE_MARKER, DELETE_FILE_MARKER, FileHunk, MOVE_TO_MARKER, ParseFailure, ParseResult,
        UPDATE_FILE_MARKER, chunks::parse_chunk,
    },
    path_expansion::expand_path,
    text::TextLine,
};
use error_stack::ResultExt as _;
use std::path::PathBuf;
pub(super) fn parse_hunks(
    lines: &[TextLine<'_>],
    line_offset: usize,
) -> ParseResult<Vec<FileHunk>> {
    let mut hunks = Vec::with_capacity(lines.len().saturating_div(3));
    let mut index = 1;
    while index + 1 < lines.len() {
        let Some(line) = lines.get(index).map(|line| line.content.trim()) else {
            break;
        };
        if let Some(path) = line.strip_prefix(ADD_FILE_MARKER) {
            let (hunk, next_index) = parse_add(lines, index, path, line_offset)?;
            hunks.push(hunk);
            index = next_index;
        } else if let Some(path) = line.strip_prefix(DELETE_FILE_MARKER) {
            hunks.push(FileHunk::Delete {
                path: parse_path(path, line_offset + index + 1)?,
            });
            index += 1;
        } else if let Some(path) = line.strip_prefix(UPDATE_FILE_MARKER) {
            let (hunk, next_index) = parse_update(lines, index, path, line_offset)?;
            hunks.push(hunk);
            index = next_index;
        } else {
            return Err(ParseFailure::hunk(
                line_offset + index + 1,
                "expected file operation marker",
            )
            .into());
        }
    }
    Ok(hunks)
}
fn parse_add(
    lines: &[TextLine<'_>],
    marker_index: usize,
    path: &str,
    line_offset: usize,
) -> ParseResult<(FileHunk, usize)> {
    let mut contents = String::new();
    let mut index = marker_index + 1;
    while index + 1 < lines.len() {
        let Some(line) = lines.get(index).copied() else {
            break;
        };
        if is_file_marker(line.content.trim()) {
            break;
        }
        let Some(content) = line.content.strip_prefix('+') else {
            return Err(ParseFailure::hunk(
                line_offset + index + 1,
                "add file lines must start with '+'",
            )
            .into());
        };
        contents.push_str(content);
        if let Some(ending) = line.ending {
            contents.push_str(ending.as_str());
        }
        index += 1;
    }
    Ok((
        FileHunk::Add {
            path: parse_path(path, line_offset + marker_index + 1)?,
            contents,
        },
        index,
    ))
}
fn parse_update(
    lines: &[TextLine<'_>],
    marker_index: usize,
    path: &str,
    line_offset: usize,
) -> ParseResult<(FileHunk, usize)> {
    let mut index = marker_index + 1;
    let move_path = parse_move_path(lines, index, line_offset)?;
    if move_path.is_some() {
        index += 1;
    }
    let mut chunks = Vec::new();
    while index + 1 < lines.len() {
        let Some(line) = lines.get(index).copied() else {
            break;
        };
        if is_file_marker(line.content.trim_end()) {
            break;
        }
        let (chunk, next_index) = parse_chunk(lines, index, chunks.is_empty(), line_offset)?;
        chunks.push(chunk);
        index = next_index;
    }
    if chunks.is_empty() && move_path.is_none() {
        return Err(ParseFailure::hunk(
            line_offset + marker_index + 1,
            "update file hunk has no changes",
        )
        .into());
    }
    Ok((
        FileHunk::Update {
            path: parse_path(path, line_offset + marker_index + 1)?,
            move_path,
            chunks,
        },
        index,
    ))
}
fn parse_move_path(
    lines: &[TextLine<'_>],
    index: usize,
    line_offset: usize,
) -> ParseResult<Option<PathBuf>> {
    let Some(line) = lines.get(index) else {
        return Ok(None);
    };
    let Some(path_text) = line.content.trim_end().strip_prefix(MOVE_TO_MARKER) else {
        return Ok(None);
    };
    Ok(Some(parse_path(path_text, line_offset + index + 1)?))
}
pub(super) fn is_file_marker(line: &str) -> bool {
    line.starts_with(ADD_FILE_MARKER)
        || line.starts_with(DELETE_FILE_MARKER)
        || line.starts_with(UPDATE_FILE_MARKER)
}
fn parse_path(path: &str, line_number: usize) -> ParseResult<PathBuf> {
    expand_path(path).change_context(ParseFailure::Path { line_number })
}
