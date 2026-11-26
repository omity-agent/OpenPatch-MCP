use core::{cell::OnceCell, ops::Range};
use error_stack::{Report, ResultExt as _};
mod index;
mod nearest;
mod ranking;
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
#[derive(Clone, Copy)]
pub(crate) struct SequenceMatch {
    pub(crate) start: usize,
    pub(crate) end: usize,
    chain: RuleChain,
}
impl SequenceMatch {
    pub(crate) const fn contiguous(start: usize, end: usize) -> Self {
        Self::new(start, end, RuleChain::RAW)
    }
    const fn new(start: usize, end: usize, chain: RuleChain) -> Self {
        Self { start, end, chain }
    }
    pub(crate) const fn range(self) -> Range<usize> {
        self.start..self.end
    }
    #[expect(
        clippy::indexing_slicing,
        reason = "Match bounds come from the same source and keep window extraction constant-time"
    )]
    pub(crate) fn slice<Item>(self, source: &[Item]) -> &[Item] {
        &source[self.range()]
    }
    pub(crate) fn line_filter(self) -> impl Fn(&str) -> bool {
        let skips_empty = self.chain.skips_empty_lines();
        move |line| !skips_empty || self.chain.key(line).is_some()
    }
}
#[derive(Debug, thiserror::Error)]
#[error("Found multiple equally close matches at lines {first} and {second}; add context")]
pub(crate) struct MatchTie {
    first: usize,
    second: usize,
}
type MatchResult = Result<Option<SequenceMatch>, MatchTie>;
type SearchResult = Result<Option<SequenceMatch>, Report<MatchTie>>;
#[derive(Debug)]
pub(crate) struct SearchWindow {
    first_line: usize,
    pattern_lines: usize,
    rule_count: usize,
    eof: bool,
}
impl core::fmt::Display for SearchWindow {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "searched from source line {} ({} pattern lines, {} normalization rules, end-of-file: {})",
            self.first_line, self.pattern_lines, self.rule_count, self.eof
        )
    }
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
    pub(crate) fn seek(&self, pattern: &[String], start: usize, eof: bool) -> SearchResult {
        self.find_in(
            [&self.raw, &self.line_content]
                .into_iter()
                .chain(&self.tolerant),
            pattern,
            start,
            eof,
        )
    }
    pub(crate) fn seek_exact(&self, pattern: &[String], start: usize, eof: bool) -> SearchResult {
        self.find_in([&self.raw], pattern, start, eof)
    }
    pub(crate) fn seek_exact_content(
        &self,
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> SearchResult {
        self.find_in([&self.raw, &self.line_content], pattern, start, eof)
    }
    pub(crate) fn seek_tolerant(
        &self,
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> SearchResult {
        self.find_in(&self.tolerant, pattern, start, eof)
    }
    fn find_in<'index>(
        &'index self,
        indexes: impl IntoIterator<Item = &'index RuleIndex<'text>>,
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> SearchResult {
        if pattern.is_empty() {
            return Ok(Some(SequenceMatch::contiguous(start, start)));
        }
        for index in indexes {
            let found = index
                .cache
                .get_or_init(|| SequenceIndex::new(self.lines, index.chain))
                .find(self.lines, pattern, start, eof)
                .attach_with(|| SearchWindow {
                    first_line: start + 1,
                    pattern_lines: pattern.len(),
                    rule_count: index.chain.rule_count(),
                    eof,
                })?;
            if found.is_some() {
                return Ok(found);
            }
        }
        Ok(None)
    }
    #[must_use]
    pub(crate) fn closest(&self, pattern: &[String]) -> Option<SequenceMatch> {
        self.nearest
            .get_or_init(|| nearest::SearchIndex::new(self.lines))
            .find(pattern)
    }
}
impl RuleIndex<'_> {
    const fn new(chain: RuleChain) -> Self {
        Self {
            chain,
            cache: OnceCell::new(),
        }
    }
}
