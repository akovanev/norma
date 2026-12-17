//! Workspace files: a saved list of folders to open together. Knows nothing
//! about the UI.
//!
//! The file is JSON:
//!
//! ```json
//! { "version": 1, "folders": [{ "path": "app" }, { "path": "/srv/shared" }] }
//! ```
//!
//! A folder inside the directory of the workspace file is stored relative to
//! it, with `/` separators, so the two can be moved or shared together. Any
//! other folder is stored as an absolute path.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// File name extension of workspace files, without the dot.
pub const EXTENSION: &str = "orion-workspace";

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct WorkspaceFile {
    version: u32,
    folders: Vec<Folder>,
}

#[derive(Serialize, Deserialize)]
struct Folder {
    path: String,
}

/// Whether `path` is named like a workspace file.
pub fn is_workspace_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == EXTENSION)
}

/// `path` with the workspace extension added, unless it already has it.
pub fn with_extension(path: PathBuf) -> PathBuf {
    if is_workspace_file(&path) {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".");
    name.push(EXTENSION);
    name.into()
}

/// The file that saving as `chosen` would replace without the save panel
/// having asked: the panel looked at the name as it was typed, and the
/// extension is added after. Reads the disk; call it from a background
/// thread.
pub fn replaced_unasked(chosen: &Path) -> Option<PathBuf> {
    if is_workspace_file(chosen) {
        return None;
    }
    let file = with_extension(chosen.to_path_buf());
    // A link that leads nowhere is still something there.
    file.symlink_metadata().is_ok().then_some(file)
}

/// Writes the workspace file `file` listing `folders`, which must be
/// absolute, as must `file`.
pub fn save(file: &Path, folders: &[PathBuf]) -> io::Result<()> {
    let directory = file.parent().unwrap_or(Path::new(""));
    let workspace = WorkspaceFile {
        version: VERSION,
        folders: folders
            .iter()
            .map(|folder| Folder {
                path: stored_path(directory, folder),
            })
            .collect(),
    };
    let mut json = serde_json::to_string_pretty(&workspace)?;
    json.push('\n');
    fs::write(file, json)
}

/// Reads the workspace file `file` and returns its folders as absolute paths,
/// given that `file` is absolute. The folders are not checked to exist.
pub fn load(file: &Path) -> io::Result<Vec<PathBuf>> {
    let json = fs::read_to_string(file)?;
    let workspace: WorkspaceFile = serde_json::from_str(&json).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("this is not a workspace file ({error})"),
        )
    })?;
    if workspace.version > VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "this workspace file was saved by a newer version of Orion (format {})",
                workspace.version
            ),
        ));
    }
    let directory = file.parent().unwrap_or(Path::new(""));
    Ok(workspace
        .folders
        .iter()
        .map(|folder| resolved_path(directory, &folder.path))
        .collect())
}

fn stored_path(directory: &Path, folder: &Path) -> String {
    match folder.strip_prefix(directory) {
        Ok(relative) if relative.as_os_str().is_empty() => ".".to_string(),
        Ok(relative) => relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => folder.to_string_lossy().into_owned(),
    }
}

fn resolved_path(directory: &Path, stored: &str) -> PathBuf {
    if Path::new(stored).is_absolute() {
        return PathBuf::from(stored);
    }
    let mut path = directory.to_path_buf();
    // Pushed one part at a time, so "/" works as the separator on Windows.
    path.extend(
        stored
            .split('/')
            .filter(|part| !part.is_empty() && *part != "."),
    );
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orion-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn knows_what_the_save_panel_did_not_ask_about() {
        let dir = temp_dir("replaced-unasked");
        let team = dir.join("team.orion-workspace");
        fs::write(&team, "{}").unwrap();

        // The panel saw "team", which is not there; the file is.
        assert_eq!(replaced_unasked(&dir.join("team")), Some(team.clone()));
        // The panel asked about this one itself.
        assert_eq!(replaced_unasked(&team), None);
        // Nothing to replace.
        assert_eq!(replaced_unasked(&dir.join("other")), None);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn adds_the_extension_only_when_missing() {
        assert_eq!(
            with_extension("/w/mine".into()),
            PathBuf::from("/w/mine.orion-workspace")
        );
        assert_eq!(
            with_extension("/w/v1.2".into()),
            PathBuf::from("/w/v1.2.orion-workspace")
        );
        assert_eq!(
            with_extension("/w/mine.orion-workspace".into()),
            PathBuf::from("/w/mine.orion-workspace")
        );
    }

    #[test]
    fn folders_survive_saving_and_loading() {
        let dir = temp_dir("workspace-roundtrip");
        let elsewhere = temp_dir("workspace-elsewhere");
        let file = dir.join("mine.orion-workspace");
        let folders = vec![dir.join("app").join("core"), dir.clone(), elsewhere.clone()];

        save(&file, &folders).unwrap();
        let json = fs::read_to_string(&file).unwrap();
        let loaded = load(&file);
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&elsewhere).unwrap();

        assert_eq!(loaded.unwrap(), folders);
        // Folders next to the file are stored relative to it.
        assert!(json.contains(r#""path": "app/core""#), "{json}");
        assert!(json.contains(r#""path": ".""#), "{json}");
    }

    #[test]
    fn a_moved_workspace_finds_its_relative_folders() {
        let old = temp_dir("workspace-old");
        let new = temp_dir("workspace-new");
        save(&old.join("w.orion-workspace"), &[old.join("app")]).unwrap();
        fs::rename(old.join("w.orion-workspace"), new.join("w.orion-workspace")).unwrap();

        let loaded = load(&new.join("w.orion-workspace"));
        fs::remove_dir_all(&old).unwrap();
        fs::remove_dir_all(&new).unwrap();
        assert_eq!(loaded.unwrap(), [new.join("app")]);
    }

    #[test]
    fn rejects_files_that_are_not_workspaces() {
        let dir = temp_dir("workspace-invalid");
        fs::write(dir.join("text.orion-workspace"), "hello").unwrap();
        fs::write(dir.join("other.orion-workspace"), r#"{"name": "x"}"#).unwrap();
        fs::write(
            dir.join("newer.orion-workspace"),
            r#"{"version": 2, "folders": []}"#,
        )
        .unwrap();

        let text = load(&dir.join("text.orion-workspace"));
        let other = load(&dir.join("other.orion-workspace"));
        let newer = load(&dir.join("newer.orion-workspace"));
        let missing = load(&dir.join("missing.orion-workspace"));
        fs::remove_dir_all(&dir).unwrap();

        assert!(
            text.unwrap_err()
                .to_string()
                .contains("not a workspace file")
        );
        assert!(
            other
                .unwrap_err()
                .to_string()
                .contains("not a workspace file")
        );
        assert!(newer.unwrap_err().to_string().contains("newer version"));
        assert!(missing.is_err());
    }
}
