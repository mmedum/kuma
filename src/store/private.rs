//! Temporary folders for copies of the store, which only the user can read.

use std::io;

use tempfile::TempDir;

/// A temporary folder that is removed when it is dropped. Other accounts of the machine share the
/// place where it stands, so only the user can open it.
#[cfg(unix)]
pub(crate) fn folder() -> io::Result<TempDir> {
    use std::os::unix::fs::PermissionsExt;

    tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
}

/// A temporary folder that is removed when it is dropped. The place where it stands belongs to one
/// user on Windows.
#[cfg(not(unix))]
pub(crate) fn folder() -> io::Result<TempDir> {
    tempfile::tempdir()
}
