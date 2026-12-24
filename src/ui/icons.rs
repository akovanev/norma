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
/// The assistant's: its own mark, what sends and what stops, what copies,
/// and the marks of what opens downwards or to the right.
pub(crate) const SPARKLE: &str = "icons/sparkle.svg";
pub(crate) const SEND: &str = "icons/send.svg";
pub(crate) const STOP: &str = "icons/stop.svg";
pub(crate) const COPY: &str = "icons/copy.svg";
pub(crate) const CHEVRON_DOWN: &str = "icons/chevron-down.svg";
pub(crate) const CHEVRON_RIGHT: &str = "icons/chevron-right.svg";
/// Beside the name of a tool that is done, and of one that is not.
pub(crate) const CHECK: &str = "icons/check.svg";
pub(crate) const CROSS: &str = "icons/cross.svg";
/// Before the name of a tab that shows what an agent the model started
/// said and did.
pub(crate) const SUBAGENT: &str = "icons/subagent.svg";
/// Norma's own mark, the four stars of its constellation joined as the
/// app's icon has them: before the row that opens the profile.
pub(crate) const NORMA: &str = "icons/norma.svg";
/// What writes a conversation out to a file.
pub(crate) const EXPORT: &str = "icons/export.svg";
/// What hides or shows the list of sessions, the editor and the panel
/// under the text, at the rail's foot: the part of the window is filled
/// in while it is shown, and only outlined (`_OFF`) while it is hidden.
pub(crate) const PANEL_LEFT: &str = "icons/panel-left.svg";
pub(crate) const PANEL_LEFT_OFF: &str = "icons/panel-left-off.svg";
pub(crate) const PANEL_CENTER: &str = "icons/panel-center.svg";
pub(crate) const PANEL_CENTER_OFF: &str = "icons/panel-center-off.svg";
pub(crate) const PANEL_BOTTOM: &str = "icons/panel-bottom.svg";
pub(crate) const PANEL_BOTTOM_OFF: &str = "icons/panel-bottom-off.svg";
/// What opens a preview of the file beside it.
pub(crate) const PREVIEW: &str = "icons/preview.svg";

/// The views of the sidebar, a button of the rail each; and the tasks,
/// on their segment of the left panel's switch.
pub(crate) const EXPLORER: &str = "icons/explorer.svg";
pub(crate) const SOURCE_CONTROL: &str = "icons/source-control.svg";
pub(crate) const SEARCH: &str = "icons/search.svg";
pub(crate) const ISSUES: &str = "icons/issues.svg";
/// What makes a new issue, and a new epic.
pub(crate) const PLUS: &str = "icons/plus.svg";
pub(crate) const NEW_EPIC: &str = "icons/new-epic.svg";
/// Beside the title of a task some chat was started from, and on the
/// button in its tab's head that starts one.
pub(crate) const CHAT: &str = "icons/chat.svg";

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
    "sparkle",
    "send",
    "stop",
    "copy",
    "chevron-down",
    "chevron-right",
    "check",
    "cross",
    "subagent",
    "norma",
    "export",
    "panel-left",
    "panel-left-off",
    "panel-center",
    "panel-center-off",
    "panel-bottom",
    "panel-bottom-off",
    "preview",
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
    "explorer",
    "source-control",
    "search",
    "issues",
    "plus",
    "new-epic",
    "chat",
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
        let paths = FileIcon::ALL
            .into_iter()
            .map(icon_path)
            .chain([FOLDER_OPEN, NEW_FILE, NEW_FOLDER])
            .chain([SPARKLE, SEND, STOP, COPY, CHEVRON_DOWN, CHEVRON_RIGHT])
            .chain([EXPORT, PANEL_LEFT, PANEL_BOTTOM])
            .chain([PANEL_LEFT_OFF, PANEL_BOTTOM_OFF])
            .chain([PANEL_CENTER, PANEL_CENTER_OFF])
            .chain([CHECK, CROSS, SUBAGENT, NORMA])
            .chain([EXPLORER, SOURCE_CONTROL, SEARCH, ISSUES, PLUS, NEW_EPIC]);
        for path in paths {
            let bytes = Assets.load(path).unwrap();
            let bytes = bytes.unwrap_or_else(|| panic!("no icon called {path}"));
            assert!(bytes.starts_with(b"<svg"), "{path} is not an SVG");
        }
        assert_eq!(Assets.list("icons/").unwrap().len(), ICONS.len());
        assert!(Assets.load("icons/none.svg").unwrap().is_none());
    }
}
