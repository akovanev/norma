//! The small pictures: the icons beside names in the tree and on its
//! buttons. Each is an SVG file in `assets/icons/`, kept inside the program
//! and handed to the UI framework by name. An SVG is drawn in one colour,
//! the one the theme has for it; what it is shows by its shape.

use std::borrow::Cow;

use gpui::{AssetSource, Hsla, Result, SharedString, Svg, prelude::*, px, svg};

use crate::model::file_icon::FileIcon;

/// How wide and tall an icon is drawn.
pub(crate) const ICON_SIZE: f32 = 14.;

pub(crate) const FOLDER_OPEN: &str = "icons/folder-open.svg";
pub(crate) const NEW_FILE: &str = "icons/new-file.svg";
pub(crate) const NEW_FOLDER: &str = "icons/new-folder.svg";

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$((
            concat!("icons/", $name, ".svg"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/", $name, ".svg")),
        )),*]
    };
}

/// Every icon, by the name it is asked for.
const ICONS: &[(&str, &[u8])] = icons![
    "file",
    "text",
    "folder",
    "folder-open",
    "new-file",
    "new-folder",
    "rust",
    "python",
    "javascript",
    "typescript",
    "json",
    "html",
    "css",
    "markdown",
    "go",
    "csharp",
    "config",
    "shell",
    "image",
    "git",
    "lock",
];

/// Where the UI framework finds the icons. Given to the application when
/// it starts (`main.rs`, and the UI test's harness); without it nothing
/// is drawn where an icon should be.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}

/// The name of the icon for a kind of file. A folder that is open has
/// [`FOLDER_OPEN`] instead.
pub(crate) fn icon_path(icon: FileIcon) -> &'static str {
    match icon {
        FileIcon::Folder => "icons/folder.svg",
        FileIcon::Rust => "icons/rust.svg",
        FileIcon::Python => "icons/python.svg",
        FileIcon::JavaScript => "icons/javascript.svg",
        FileIcon::TypeScript => "icons/typescript.svg",
        FileIcon::Json => "icons/json.svg",
        FileIcon::Html => "icons/html.svg",
        FileIcon::Css => "icons/css.svg",
        FileIcon::Markdown => "icons/markdown.svg",
        FileIcon::Go => "icons/go.svg",
        FileIcon::CSharp => "icons/csharp.svg",
        FileIcon::Config => "icons/config.svg",
        FileIcon::Shell => "icons/shell.svg",
        FileIcon::Image => "icons/image.svg",
        FileIcon::Git => "icons/git.svg",
        FileIcon::Lock => "icons/lock.svg",
        FileIcon::Text => "icons/text.svg",
        FileIcon::File => "icons/file.svg",
    }
}

/// The icon called `path`, in `color`. The colour has to be given here:
/// an SVG does not take the colour of the text around it.
pub(crate) fn icon(path: &'static str, color: Hsla) -> Svg {
    svg()
        .path(path)
        .size(px(ICON_SIZE))
        .flex_none()
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_in_the_program() {
        let paths =
            FileIcon::ALL
                .into_iter()
                .map(icon_path)
                .chain([FOLDER_OPEN, NEW_FILE, NEW_FOLDER]);
        for path in paths {
            let bytes = Assets.load(path).unwrap();
            let bytes = bytes.unwrap_or_else(|| panic!("no icon called {path}"));
            assert!(bytes.starts_with(b"<svg"), "{path} is not an SVG");
        }
        assert_eq!(Assets.list("icons/").unwrap().len(), ICONS.len());
        assert!(Assets.load("icons/none.svg").unwrap().is_none());
    }
}
