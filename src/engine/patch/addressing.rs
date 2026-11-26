use crate::{
    operation::{FileProblem, OperationError, OperationResult, RelatedPath},
    parser::FileHunk,
    service::RuntimeError,
};
use core::cell::OnceCell;
use error_stack::{Report, ResultExt as _};
use smallvec::SmallVec;
use std::{
    ffi::OsStr,
    io,
    path::{Component, Path, PathBuf},
};
#[derive(Default)]
pub(crate) struct WorkingDirectory {
    current: OnceCell<PathBuf>,
}
pub(crate) struct BoundPath {
    pub(super) path: PathBuf,
    pub(super) relative: bool,
}
impl AsRef<Path> for BoundPath {
    fn as_ref(&self) -> &Path {
        self.path.as_path()
    }
}
impl WorkingDirectory {
    pub(crate) fn bind_hunk(&self, hunk: FileHunk) -> OperationResult<FileHunk<BoundPath>> {
        match hunk {
            FileHunk::Add { path, contents } => {
                if !path.is_absolute() {
                    return Err(OperationError::RelativeAdd.into());
                }
                Ok(FileHunk::Add {
                    path: self.bind(path)?,
                    contents,
                })
            }
            FileHunk::Delete { path } => {
                if !path.is_absolute() {
                    return Err(OperationError::RelativeDelete.into());
                }
                Ok(FileHunk::Delete {
                    path: self.bind(path)?,
                })
            }
            FileHunk::Update {
                path,
                move_path,
                chunks,
            } => Ok(FileHunk::Update {
                path: self.bind(path)?,
                move_path: move_path.map(|target| self.bind(target)).transpose()?,
                chunks,
            }),
        }
    }
    fn bind(&self, path: PathBuf) -> OperationResult<BoundPath> {
        let relative = !path.is_absolute();
        let absolute = if relative { self.anchor(&path)? } else { path };
        let resolved = resolve_entry(&absolute)
            .attach_with(|| format!("requested patch path: {}", absolute.display()))?;
        Ok(BoundPath {
            path: resolved,
            relative,
        })
    }
    fn anchor(&self, path: &Path) -> OperationResult<PathBuf> {
        if path.as_os_str().is_empty() {
            return Err(OperationError::EmptyPath.into());
        }
        if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
            return Err(OperationError::RootedRelativePath.into());
        }
        let current = self.current.get_or_try_init(|| {
            std::env::current_dir()
                .change_context(OperationError::Runtime(RuntimeError::WorkingDirectory))
                .attach_with(|| RelatedPath::new(path))
        })?;
        Ok(current.join(path))
    }
}
fn resolve_entry(input: &Path) -> OperationResult<PathBuf> {
    const ACTION: &str = "Failed to resolve patch path";
    if !input.file_name().is_some_and(|name| {
        input
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes())
    }) {
        return Err(
            Report::new(OperationError::file_input(ACTION, FileProblem::InvalidPath))
                .attach(RelatedPath::new(input)),
        );
    }
    #[cfg(windows)]
    let absolute = std::path::absolute(input)
        .map_err(|error| OperationError::path_access(ACTION, input, error))?;
    #[cfg(windows)]
    let path = absolute.as_path();
    #[cfg(not(windows))]
    let path = input;
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => {
            return path
                .canonicalize()
                .map_err(|error| OperationError::path_access(ACTION, path, error));
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(OperationError::path_access(ACTION, path, error)),
    }
    let (parent, name) = path.parent().zip(path.file_name()).ok_or_else(|| {
        Report::new(OperationError::file_input(ACTION, FileProblem::InvalidPath))
            .attach(RelatedPath::new(path))
    })?;
    Ok(resolve_directory(parent)?.join(name))
}
fn resolve_directory(mut directory: &Path) -> OperationResult<PathBuf> {
    const ACTION: &str = "Failed to resolve patch directory";
    let mut missing = SmallVec::<[&OsStr; 4]>::new();
    loop {
        match directory.canonicalize() {
            Ok(mut existing) => {
                let metadata = existing
                    .metadata()
                    .map_err(|error| OperationError::path_access(ACTION, &existing, error))?;
                if !metadata.is_dir() {
                    return Err(Report::new(OperationError::file_input(
                        ACTION,
                        FileProblem::InvalidParent,
                    ))
                    .attach(RelatedPath::new(directory)));
                }
                existing.extend(missing.into_iter().rev());
                return Ok(existing);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let Some((parent, name)) = directory.parent().zip(directory.file_name()) else {
                    return Err(OperationError::path_access(ACTION, directory, error));
                };
                match directory.symlink_metadata() {
                    Ok(_) => {
                        return Err(Report::new(error)
                            .change_context(OperationError::file_input(
                                ACTION,
                                FileProblem::MissingTarget,
                            ))
                            .attach(RelatedPath::new(directory)));
                    }
                    Err(cause) if cause.kind() == io::ErrorKind::NotFound => {}
                    Err(cause) => {
                        return Err(
                            OperationError::path_access(ACTION, directory, cause).attach(error)
                        );
                    }
                }
                missing.push(name);
                directory = parent;
            }
            Err(error) => return Err(OperationError::path_access(ACTION, directory, error)),
        }
    }
}
pub(super) fn verify_source_type(path: &Path) -> OperationResult<()> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => {
            Err(Report::new(OperationError::RelativeSourceType).attach(RelatedPath::new(path)))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(OperationError::path_access(
            "Failed to inspect relative patch source",
            path,
            error,
        )),
    }
}
