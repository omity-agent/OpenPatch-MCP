use crate::{operation::PathContext, parser::FileHunk};
use core::cell::OnceCell;
use smallvec::SmallVec;
use std::{
    ffi::OsStr,
    io,
    path::{Component, Path, PathBuf},
};
#[derive(Default)]
pub(crate) struct WorkingDirectory {
    current: OnceCell<io::Result<PathBuf>>,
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
    pub(crate) fn bind_hunk(&self, hunk: FileHunk) -> anyhow::Result<FileHunk<BoundPath>> {
        match hunk {
            FileHunk::Add { path, contents } => {
                anyhow::ensure!(
                    path.is_absolute(),
                    "Adding a file requires an absolute path; there is no old content to verify a relative path"
                );
                Ok(FileHunk::Add {
                    path: self.bind(path)?,
                    contents,
                })
            }
            FileHunk::Delete { path } => {
                anyhow::ensure!(
                    path.is_absolute(),
                    "Deleting a file requires an absolute path; delete hunks do not specify the expected content"
                );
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
    fn bind(&self, path: PathBuf) -> anyhow::Result<BoundPath> {
        let relative = !path.is_absolute();
        let absolute = if relative { self.anchor(&path)? } else { path };
        let resolved = resolve_entry(&absolute).map_err(|error| {
            PathContext::new("Failed to resolve patch path", &absolute).with_source(error)
        })?;
        Ok(BoundPath {
            path: resolved,
            relative,
        })
    }
    fn anchor(&self, path: &Path) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(!path.as_os_str().is_empty(), "Patch path is empty");
        anyhow::ensure!(
            !path.has_root() && !matches!(path.components().next(), Some(Component::Prefix(_))),
            "Patch path must be absolute or relative to the process working directory without a drive or root prefix"
        );
        let current = self
            .current
            .get_or_init(std::env::current_dir)
            .as_ref()
            .map_err(|error| {
                anyhow::anyhow!("Failed to get the process working directory: {error}")
            })?;
        Ok(current.join(path))
    }
}
fn resolve_entry(input: &Path) -> io::Result<PathBuf> {
    if !input.file_name().is_some_and(|name| {
        input
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes())
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "patch path must name a file",
        ));
    }
    #[cfg(windows)]
    let absolute = std::path::absolute(input)?;
    #[cfg(windows)]
    let path = absolute.as_path();
    #[cfg(not(windows))]
    let path = input;
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_file() => return path.canonicalize(),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let (parent, name) = path
        .parent()
        .zip(path.file_name())
        .ok_or(io::ErrorKind::InvalidInput)?;
    Ok(resolve_directory(parent)?.join(name))
}
fn resolve_directory(mut directory: &Path) -> io::Result<PathBuf> {
    let mut missing = SmallVec::<[&OsStr; 4]>::new();
    loop {
        match directory.canonicalize() {
            Ok(mut existing) => {
                if !existing.metadata()?.is_dir() {
                    return Err(io::ErrorKind::NotADirectory.into());
                }
                existing.extend(missing.into_iter().rev());
                return Ok(existing);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let Some((parent, name)) = directory.parent().zip(directory.file_name()) else {
                    return Err(error);
                };
                match directory.symlink_metadata() {
                    Ok(_) => return Err(error),
                    Err(cause) if cause.kind() == io::ErrorKind::NotFound => {}
                    Err(cause) => return Err(cause),
                }
                missing.push(name);
                directory = parent;
            }
            Err(error) => return Err(error),
        }
    }
}
pub(super) fn verify_source_type(path: &Path) -> anyhow::Result<()> {
    match path.symlink_metadata() {
        Ok(metadata) => anyhow::ensure!(
            metadata.is_file(),
            PathContext::new("Relative patch requires a regular source file", path)
        ),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(
                PathContext::new("Failed to inspect relative patch source", path)
                    .with_source(error)
                    .into(),
            );
        }
    }
    Ok(())
}
