use super::Sequence;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextLine<'text> {
    pub(crate) source: &'text str,
    pub(crate) content: &'text str,
    pub(crate) ending: Option<Sequence>,
}
pub(crate) fn lines(contents: &str) -> impl Iterator<Item = TextLine<'_>> + Clone {
    let mut remaining = contents;
    core::iter::from_fn(move || {
        if remaining.is_empty() {
            return None;
        }
        let end = memchr::memchr2(b'\r', b'\n', remaining.as_bytes());
        let line = if let Some(index) = end {
            let (content, suffix) = remaining.split_at(index);
            let sequence = if suffix.starts_with("\r\n") {
                Sequence::CrLf
            } else if suffix.starts_with('\r') {
                Sequence::Cr
            } else {
                Sequence::Lf
            };
            let (source, remainder) = remaining.split_at(index + sequence.as_str().len());
            remaining = remainder;
            TextLine {
                source,
                content,
                ending: Some(sequence),
            }
        } else {
            let content = remaining;
            remaining = "";
            TextLine {
                source: content,
                content,
                ending: None,
            }
        };
        Some(line)
    })
}
