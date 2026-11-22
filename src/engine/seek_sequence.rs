use core::cell::OnceCell;
mod index;
mod nearest;
mod rules;
use index::SequenceIndex;
use rules::RuleChain;
pub(crate) struct LineSearchIndex<'slice, 'text> {
    lines: &'slice [&'text str],
    raw: RuleIndex<'text>,
    line_content: RuleIndex<'text>,
    tolerant: Vec<RuleIndex<'text>>,
    nearest: OnceCell<nearest::SearchIndex>,
}
struct RuleIndex<'text> {
    chain: RuleChain,
    cache: OnceCell<SequenceIndex<'text>>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SequenceMatch {
    pub(crate) start: usize,
    pub(crate) length: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UniqueMatchError {
    Missing,
    Ambiguous,
}
impl<'slice, 'text> LineSearchIndex<'slice, 'text> {
    #[must_use]
    pub(crate) fn new(lines: &'slice [&'text str]) -> Self {
        Self {
            lines,
            raw: RuleIndex::new(RuleChain::RAW),
            line_content: RuleIndex::new(RuleChain::LINE_CONTENT),
            tolerant: RuleChain::tolerant_prefixes().map(RuleIndex::new).collect(),
            nearest: OnceCell::new(),
        }
    }
    #[must_use]
    pub(crate) fn seek(
        &self,
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> Option<SequenceMatch> {
        self.seek_exact(pattern, start, eof).or_else(|| {
            self.tolerant
                .iter()
                .find_map(|index| index.find(self.lines, pattern, start, eof))
        })
    }
    #[must_use]
    pub(crate) fn seek_exact(
        &self,
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> Option<SequenceMatch> {
        self.raw
            .find(self.lines, pattern, start, eof)
            .or_else(|| self.line_content.find(self.lines, pattern, start, eof))
    }
    pub(crate) fn seek_unique(
        &self,
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> Result<SequenceMatch, UniqueMatchError> {
        let found = self
            .line_content
            .find(self.lines, pattern, start, eof)
            .ok_or(UniqueMatchError::Missing)?;
        if !eof
            && self
                .line_content
                .find(self.lines, pattern, found.start + 1, false)
                .is_some()
        {
            return Err(UniqueMatchError::Ambiguous);
        }
        Ok(found)
    }
    #[must_use]
    pub(crate) fn closest(&self, pattern: &[String]) -> Option<SequenceMatch> {
        self.nearest
            .get_or_init(|| nearest::SearchIndex::new(self.lines))
            .find(pattern)
    }
}
impl<'text> RuleIndex<'text> {
    const fn new(chain: RuleChain) -> Self {
        Self {
            chain,
            cache: OnceCell::new(),
        }
    }
    fn find(
        &self,
        lines: &[&'text str],
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> Option<SequenceMatch> {
        if pattern.is_empty() {
            return Some(SequenceMatch { start, length: 0 });
        }
        self.cache
            .get_or_init(|| SequenceIndex::new(lines, self.chain))
            .find(pattern, start, eof)
    }
}
