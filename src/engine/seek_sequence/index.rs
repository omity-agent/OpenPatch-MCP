use super::{MatchResult, SequenceMatch, ranking, rules::RuleChain};
use alloc::borrow::Cow;
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use smallvec::SmallVec;
type Posting = SmallVec<[usize; 1]>;
type PatternKeys = SmallVec<[usize; 8]>;
pub(super) struct SequenceIndex<'text> {
    chain: RuleChain,
    entries: Vec<LineEntry>,
    postings: IndexMap<Cow<'text, str>, Posting, FxBuildHasher>,
}
struct LineEntry {
    line_index: usize,
    key_id: usize,
}
impl<'text> SequenceIndex<'text> {
    pub(super) fn new(lines: &[&'text str], chain: RuleChain) -> Self {
        let mut index = Self {
            chain,
            entries: Vec::with_capacity(lines.len()),
            postings: IndexMap::with_capacity_and_hasher(lines.len(), FxBuildHasher),
        };
        for (line_index, line) in lines.iter().enumerate() {
            index.push_line(line_index, line);
        }
        index
    }
    pub(super) fn find(
        &self,
        lines: &[&str],
        pattern: &[String],
        start: usize,
        eof: bool,
    ) -> MatchResult {
        let Some(pattern_keys) = self.pattern_keys(pattern) else {
            return Ok(None);
        };
        if pattern_keys.is_empty() || pattern_keys.len() > self.entries.len() {
            return Ok(None);
        }
        let last_entry_start = self.entries.len() - pattern_keys.len();
        if self
            .entries
            .get(last_entry_start)
            .is_none_or(|entry| start > entry.line_index)
        {
            return Ok(None);
        }
        if eof {
            return Ok(self.window_matches(last_entry_start, &pattern_keys));
        }
        let Some(candidates) = self.anchor_matches(&pattern_keys, start, last_entry_start) else {
            return Ok(None);
        };
        ranking::select(candidates, pattern, lines, self.chain.is_raw())
    }
    fn push_line(&mut self, index: usize, line: &'text str) {
        let Some(key) = self.chain.key(line) else {
            return;
        };
        let entry = self.postings.entry(key);
        let key_id = entry.index();
        let entry_index = self.entries.len();
        entry.or_default().push(entry_index);
        self.entries.push(LineEntry {
            line_index: index,
            key_id,
        });
    }
    fn pattern_keys(&self, pattern: &[String]) -> Option<PatternKeys> {
        let mut pattern_keys = SmallVec::new();
        for line in pattern {
            let Some(key) = self.chain.key(line) else {
                continue;
            };
            pattern_keys.push(self.postings.get_index_of(key.as_ref())?);
        }
        Some(pattern_keys)
    }
    fn anchor_matches(
        &self,
        pattern_keys: &[usize],
        start: usize,
        last_entry_start: usize,
    ) -> Option<impl Iterator<Item = SequenceMatch>> {
        let anchor_offset = self.rarest_pattern_offset(pattern_keys)?;
        let anchor_key = *pattern_keys.get(anchor_offset)?;
        let (_, anchor_postings) = self.postings.get_index(anchor_key)?;
        let lower = self
            .entries
            .partition_point(|entry| entry.line_index < start)
            .checked_add(anchor_offset)?;
        let upper = last_entry_start + anchor_offset;
        let first = anchor_postings.partition_point(|index| *index < lower);
        Some(
            anchor_postings
                .iter()
                .skip(first)
                .take_while(move |index| **index <= upper)
                .filter_map(move |&entry_index| {
                    self.window_matches(entry_index - anchor_offset, pattern_keys)
                }),
        )
    }
    fn rarest_pattern_offset(&self, pattern_keys: &[usize]) -> Option<usize> {
        let mut rarest = None;
        for (offset, key_id) in pattern_keys.iter().copied().enumerate() {
            let (_, posting) = self.postings.get_index(key_id)?;
            let posting_count = posting.len();
            if rarest.is_none_or(|(_, rarest_count)| posting_count < rarest_count) {
                rarest = Some((offset, posting_count));
            }
        }
        rarest.map(|(offset, _)| offset)
    }
    fn window_matches(&self, entry_start: usize, pattern_keys: &[usize]) -> Option<SequenceMatch> {
        let entry_end = entry_start.checked_add(pattern_keys.len())?;
        let window = self.entries.get(entry_start..entry_end)?;
        if !window
            .iter()
            .zip(pattern_keys)
            .all(|(entry, pattern_key)| entry.key_id == *pattern_key)
        {
            return None;
        }
        let first = window.first()?;
        let last = window.last()?;
        Some(SequenceMatch::new(
            first.line_index,
            last.line_index + 1,
            self.chain,
        ))
    }
}
