use crate::text::LineEndings;
use diffy::DiffOptions;
use error_stack::{Report, ResultExt as _};
#[derive(Debug, thiserror::Error)]
pub(in crate::service::operation) enum MergeError {
    #[error("current file changes conflict with the operation being undone")]
    Conflict,
    #[error("operation is already undone")]
    AlreadyUndone,
}
type MergeResult<T> = Result<T, Report<MergeError>>;
pub(super) fn reverse_contents(before: &str, after: &str, current: &str) -> MergeResult<String> {
    if current == after {
        return Ok(before.to_owned());
    }
    let line_endings = LineEndings::detect(current);
    let normalized_before = LineEndings::normalize(before);
    let normalized_after = LineEndings::normalize(after);
    let normalized_current = LineEndings::normalize(current);
    let reversed = reverse_normalized(&normalized_before, &normalized_after, &normalized_current)?;
    Ok(line_endings.render(reversed))
}
fn reverse_normalized(before: &str, after: &str, current: &str) -> MergeResult<String> {
    if after == before {
        return Ok(current.to_owned());
    }
    if current == before {
        return Err(MergeError::AlreadyUndone.into());
    }
    let mut options = DiffOptions::new();
    options.set_context_len(0);
    let reversed = transfer_changes(&options, after, before, current)
        .attach("reversing the recorded edit against the current file")?;
    let locally_modified_before = transfer_changes(&options, after, current, before)
        .attach("replaying independent changes against the recorded before state")?;
    if reversed != locally_modified_before {
        return Err(Report::new(MergeError::Conflict).attach(format!(
            "merged results differ ({} bytes vs {} bytes)",
            reversed.len(),
            locally_modified_before.len()
        )));
    }
    Ok(reversed)
}
fn transfer_changes(
    options: &DiffOptions,
    source: &str,
    target: &str,
    destination: &str,
) -> MergeResult<String> {
    let patch = options.create_patch(source, target);
    diffy::apply(destination, &patch)
        .change_context(MergeError::Conflict)
        .attach_with(|| {
            format!(
                "normalized file lengths: {} source, {} target, {} destination bytes",
                source.len(),
                target.len(),
                destination.len()
            )
        })
}
