use crate::parser::{BEGIN_PATCH_MARKER, END_PATCH_MARKER, FileHunk, ParseFailure, ParseResult};
use crate::text::TextLine;
use error_stack::Report;
pub(super) fn parse_patch_lines(patch: &str) -> ParseResult<Vec<FileHunk>> {
    let without_leading = patch.trim_start();
    let trimmed_patch = without_leading.trim_end();
    let (leading, _) = patch.split_at(patch.len() - without_leading.len());
    let leading_lines = crate::text::lines(leading)
        .filter(|line| line.ending.is_some())
        .count();
    let mut lines = Vec::with_capacity(crate::text::line_count(trimmed_patch));
    lines.extend(crate::text::lines(trimmed_patch));
    let (patch_lines, wrapper_lines) = check_lenient(&lines)?;
    crate::parser::hunks::parse_hunks(patch_lines, leading_lines + wrapper_lines)
}
fn check_lenient<'line>(
    original_lines: &'line [TextLine<'line>],
) -> ParseResult<(&'line [TextLine<'line>], usize)> {
    if let Some((first, remaining)) = original_lines.split_first()
        && matches!(first.content, "<<EOF" | "<<'EOF'" | "<<\"EOF\"")
        && let Some((last, body)) = remaining.split_last()
        && last.content.ends_with("EOF")
        && body.len() >= 2
    {
        Ok((check_strict(body)?, 1))
    } else {
        Ok((check_strict(original_lines)?, 0))
    }
}
fn check_strict<'line>(lines: &'line [TextLine<'line>]) -> ParseResult<&'line [TextLine<'line>]> {
    let first_trimmed = lines.first().map(|line| line.content.trim());
    let last_trimmed = lines.last().map(|line| line.content.trim());
    match (first_trimmed, last_trimmed) {
        (Some(first), Some(last)) if first == BEGIN_PATCH_MARKER && last == END_PATCH_MARKER => {
            Ok(lines)
        }
        (Some(first), _) if first != BEGIN_PATCH_MARKER => Err(Report::new(ParseFailure::Patch(
            "The first line of the patch must be '*** Begin Patch'",
        ))),
        _ => Err(Report::new(ParseFailure::Patch(
            "The last line of the patch must be '*** End Patch'",
        ))),
    }
}
