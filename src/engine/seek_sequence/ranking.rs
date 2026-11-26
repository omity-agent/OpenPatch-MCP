use super::{MatchResult, MatchTie, SequenceMatch};
use rapidfuzz::distance::levenshtein::{Args, BatchComparator};

pub(super) fn select(
    mut candidates: impl Iterator<Item = SequenceMatch>,
    pattern: &[String],
    lines: &[&str],
    raw: bool,
) -> MatchResult {
    let Some(first) = candidates.next() else {
        return Ok(None);
    };
    let Some(second) = candidates.next() else {
        return Ok(Some(first));
    };
    if raw {
        return Err(tie_between(first, second));
    }

    let scorer = BatchComparator::new(pattern.iter().flat_map(|line| line.chars()));
    let characters =
        |candidate: SequenceMatch| candidate.slice(lines).iter().flat_map(|line| line.chars());
    let mut best = first;
    let mut best_distance = scorer.distance(characters(first));
    let mut tie = None;
    for candidate in core::iter::once(second).chain(candidates) {
        let Some(distance) = scorer.distance_with_args(
            characters(candidate),
            &Args::default().score_cutoff(best_distance),
        ) else {
            continue;
        };
        if distance < best_distance {
            best = candidate;
            best_distance = distance;
            tie = None;
        } else if tie.is_none() {
            tie = Some(tie_between(best, candidate));
            if best_distance == 0 {
                break;
            }
        }
    }
    tie.map_or(Ok(Some(best)), Err)
}

const fn tie_between(first: SequenceMatch, second: SequenceMatch) -> MatchTie {
    MatchTie {
        first: first.start + 1,
        second: second.start + 1,
    }
}
