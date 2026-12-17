//! Names of files and folders, as they are shown to the user.

use std::path::Path;

/// The last component of a path, or the whole path for a drive or `/`.
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// The name of a workspace file without its extension.
pub fn workspace_name(file: &Path) -> String {
    file.file_stem()
        .unwrap_or(file.as_os_str())
        .to_string_lossy()
        .into_owned()
}
