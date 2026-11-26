use super::super::{
    FileProblem, OperationError, OperationResult, RelatedPath, model::FileState, store::Transition,
};
use crate::service::RuntimeError;
use atomic_write_file::AtomicWriteFile;
use error_stack::{Report, ResultExt as _};
use std::{
    fs,
    io::{self, BufRead as _, Write as _},
    path::Path,
};
type FileResult<T> = Result<T, Report<RuntimeError>>;
pub(crate) fn snapshot(path: &Path, action: &'static str) -> OperationResult<FileState> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(FileState::present(contents)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => match is_missing(path) {
            Ok(true) => Ok(FileState::Missing),
            Ok(false) => Err(Report::new(error)
                .change_context(OperationError::file_input(
                    action,
                    FileProblem::MissingTarget,
                ))
                .attach(RelatedPath::new(path))),
            Err(cause) => Err(OperationError::path_access(action, path, cause)
                .attach(error)
                .attach("checking the entry after a failed read")),
        },
        #[cfg(windows)]
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let report = OperationError::path_access(action, path, error);
            match fs::metadata(path) {
                Ok(metadata) if metadata.is_dir() => Err(report
                    .change_context(OperationError::file_input(action, FileProblem::Directory))),
                Ok(_) => Err(report),
                Err(cause) => Err(report
                    .attach(cause)
                    .attach("probing entry type after access was denied")),
            }
        }
        Err(error) => Err(OperationError::path_access(action, path, error)),
    }
}
pub(super) fn is_missing(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}
pub(crate) fn verify(transitions: &[Transition]) -> FileResult<()> {
    for transition in transitions {
        if !state_matches(&transition.path, &transition.before)
            .attach("validating the file state before preparing operation intent")?
        {
            return Err(Report::new(RuntimeError::File(
                "file changed concurrently before operation could be committed",
            ))
            .attach(RelatedPath::new(&transition.path))
            .attach(format!(
                "expected before state: {}",
                describe_state(&transition.before)
            )));
        }
    }
    Ok(())
}
pub(crate) fn publish(transitions: &[Transition]) -> FileResult<()> {
    let pending = transitions
        .iter()
        .map(needs_write)
        .collect::<FileResult<Vec<_>>>()
        .attach("checking every file before publication")?;
    for (index, (transition, changed)) in transitions.iter().zip(pending).enumerate() {
        let progress = || format!("publishing file {} of {}", index + 1, transitions.len());
        if changed && needs_write(transition).attach_with(progress)? {
            write_state(&transition.path, &transition.after).attach_with(progress)?;
        }
    }
    Ok(())
}
fn needs_write(transition: &Transition) -> FileResult<bool> {
    if state_matches(&transition.path, &transition.before)
        .attach("comparing the recorded before state")?
    {
        return Ok(transition.before != transition.after);
    }
    if !state_matches(&transition.path, &transition.after)
        .attach("comparing the recorded after state")?
    {
        return Err(Report::new(RuntimeError::File(
            "file changed outside the recorded operation",
        ))
        .attach(RelatedPath::new(&transition.path))
        .attach(format!(
            "file matches neither before ({}) nor after ({})",
            describe_state(&transition.before),
            describe_state(&transition.after)
        )));
    }
    Ok(false)
}
fn describe_state(state: &FileState) -> String {
    state.contents().map_or_else(
        || String::from("absent"),
        |contents| format!("{} bytes", contents.len()),
    )
}
fn state_matches(path: &Path, expected: &FileState) -> FileResult<bool> {
    compare_state(path, expected)
        .attach_with(|| RelatedPath::new(path))
        .attach_with(|| format!("expected file state: {}", describe_state(expected)))
}
fn compare_state(path: &Path, expected: &FileState) -> FileResult<bool> {
    let Some(expected_contents) = expected.contents() else {
        return is_missing(path).change_context(RuntimeError::File("failed to inspect file state"));
    };
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(Report::new(error).change_context(RuntimeError::File(
                "failed to open file for state verification",
            )));
        }
    };
    let expected_bytes = expected_contents.as_bytes();
    let actual_len = file
        .metadata()
        .change_context(RuntimeError::File("failed to read file size"))?
        .len();
    let expected_len = u64::try_from(expected_bytes.len()).change_context(
        RuntimeError::Invariant("expected file size cannot be represented as u64"),
    )?;
    if actual_len != expected_len {
        return Ok(false);
    }
    let mut compared_bytes = 0_usize;
    let mut reader = io::BufReader::new(file);
    loop {
        let available = reader
            .fill_buf()
            .change_context(RuntimeError::File(
                "failed to read file while verifying its recorded state",
            ))
            .attach_with(|| format!("read offset: {compared_bytes} bytes"))?;
        if available.is_empty() {
            return Ok(compared_bytes == expected_bytes.len());
        }
        let available_len = available.len();
        let next_compared_bytes = compared_bytes.checked_add(available_len).ok_or_else(|| {
            Report::new(RuntimeError::Invariant(
                "file size overflowed while comparing file state",
            ))
            .attach(format!(
                "offset: {compared_bytes} bytes; buffer: {available_len} bytes"
            ))
        })?;
        let Some(expected_chunk) = expected_bytes.get(compared_bytes..next_compared_bytes) else {
            return Ok(false);
        };
        if expected_chunk != available {
            return Ok(false);
        }
        compared_bytes = next_compared_bytes;
        reader.consume(available_len);
    }
}
pub(crate) fn write_state(path: &Path, state: &FileState) -> FileResult<()> {
    publish_state(path, state)
        .attach_with(|| RelatedPath::new(path))
        .attach_with(|| format!("desired file state: {}", describe_state(state)))
}
fn publish_state(path: &Path, state: &FileState) -> FileResult<()> {
    if let Some(contents) = state.contents() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .change_context(RuntimeError::File("failed to create file parent directory"))
                .attach_with(|| RelatedPath::new(parent))?;
        }
        let mut file = AtomicWriteFile::open(path)
            .change_context(RuntimeError::File("failed to open atomic file writer"))?;
        file.write_all(contents.as_bytes())
            .change_context(RuntimeError::File("failed to write updated file contents"))?;
        file.commit().change_context(RuntimeError::File(
            "failed to commit atomic file replacement",
        ))?;
    } else {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(
                    Report::new(error).change_context(RuntimeError::File("failed to remove file"))
                );
            }
        }
    }
    Ok(())
}
