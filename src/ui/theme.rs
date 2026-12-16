//! The colours of the app.

use gpui::{Hsla, rgb};

pub(crate) struct Theme {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub accent: Hsla,
    pub selection: Hsla,
    pub warning: Hsla,
}

pub(crate) fn theme() -> Theme {
    Theme {
        background: rgb(0x1e1e1e).into(),
        sidebar: rgb(0x252526).into(),
        border: rgb(0x3c3c3c).into(),
        text: rgb(0xcccccc).into(),
        text_muted: rgb(0x858585).into(),
        hover: rgb(0x2a2d2e).into(),
        selected: rgb(0x37373d).into(),
        accent: rgb(0x0e639c).into(),
        selection: rgb(0x264f78).into(),
        warning: rgb(0xcca700).into(),
    }
}
