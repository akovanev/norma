//! The colours of the app.

use gpui::{Hsla, rgb};

use crate::model::syntax::TokenKind;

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
    /// Behind text that was searched for.
    pub found: Hsla,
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
        found: rgb(0x5a4a1f).into(),
        warning: rgb(0xcca700).into(),
    }
}

/// The colour of a piece of code, by what it is.
pub(crate) fn syntax_color(kind: TokenKind) -> Hsla {
    let color = match kind {
        TokenKind::Comment => 0x6a9955,
        TokenKind::String => 0xce9178,
        TokenKind::Number => 0xb5cea8,
        TokenKind::Keyword | TokenKind::Tag | TokenKind::Heading | TokenKind::Strong => 0x569cd6,
        TokenKind::Control | TokenKind::Emphasis => 0xc586c0,
        TokenKind::Function => 0xdcdcaa,
        TokenKind::Type => 0x4ec9b0,
        TokenKind::Variable | TokenKind::Attribute => 0x9cdcfe,
        TokenKind::Regex => 0xd16969,
        TokenKind::Punctuation => 0x808080,
        TokenKind::Link => 0x4e94ce,
    };
    rgb(color).into()
}
