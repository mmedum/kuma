//! Temporary folders for copies of the store, which only the user can read.

use std::io;

use tempfile::{Builder, TempDir};

/// A temporary folder that is removed when it is dropped. Other accounts of the machine share the
/// place where it stands, so on Unix only the user can open it.
pub(crate) fn folder() -> io::Result<TempDir> {
    let mut builder = Builder::new();
    // On Windows, the temporary folder itself belongs to one user.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    builder.tempdir()
}
