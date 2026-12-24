//! The colours of the app: a dark set and a light one, and which of the
//! two is in use.

use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};

use gpui::{Hsla, hsla, rgb};

use crate::model::{file_icon::FileIcon, openapi::Method, syntax::TokenKind};

pub(crate) struct Theme {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub accent: Hsla,
    /// Text on top of `accent`.
    pub on_accent: Hsla,
    pub selection: Hsla,
    /// Behind text that was searched for.
    pub found: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    /// The dot of a conversation whose model is at work.
    pub working: Hsla,
    /// The dot of one that is not: done, not started, or waiting on the
    /// user.
    pub idle: Hsla,
    /// Where a link leads from, in a text that is read.
    pub link: Hsla,
    /// Behind what the user said in a conversation.
    pub chat_mine: Hsla,
    /// Behind a block of code in an answer, and behind code in a line of
    /// its words.
    pub code_block: Hsla,
    pub code_inline: Hsla,
    /// The icons beside names in the tree, which are one colour each: a
    /// folder's, then orange, yellow, blue, cyan, green, purple, red and
    /// grey for the kinds of file (`icon_color`).
    icons: [u32; 9],
    /// Names of files by what git says of them.
    pub git_modified: Hsla,
    pub git_added: Hsla,
    pub git_untracked: Hsla,
    pub git_deleted: Hsla,
    pub git_conflicted: Hsla,
    pub git_ignored: Hsla,
    /// Beside a line that differs from what git has, and where lines that
    /// git has are gone.
    pub line_changed: Hsla,
    pub lines_deleted: Hsla,
    /// Behind a line that was put in, and one that was taken out, where
    /// two texts are compared.
    pub diff_added: Hsla,
    pub diff_removed: Hsla,
    /// Over the window under a popup (Setup): the parts under it dimmed.
    pub cover: Hsla,
    /// The methods of an API's operations, in a preview of its spec: GET,
    /// POST, PUT, DELETE, PATCH, and the others (`method_color`).
    methods: [u32; 6],
    /// The sixteen colours programs in a terminal ask for by number: black,
    /// red, green, yellow, blue, magenta, cyan, white, then the bright ones.
    pub ansi: [Hsla; 16],
    /// Those of the sixteen that would not show as text on the background
    /// (black on dark, white on light), and what such text is drawn in
    /// instead. Behind text they stay as they are.
    ansi_faint: [(u8, u32); 2],
    syntax: Syntax,
}

/// The colours of code.
struct Syntax {
    comment: u32,
    string: u32,
    number: u32,
    keyword: u32,
    control: u32,
    function: u32,
    kind: u32,
    variable: u32,
    regex: u32,
    punctuation: u32,
    link: u32,
}

static DARK: LazyLock<Theme> = LazyLock::new(|| Theme {
    background: rgb(0x1e1e1e).into(),
    sidebar: rgb(0x252526).into(),
    border: rgb(0x3c3c3c).into(),
    text: rgb(0xcccccc).into(),
    text_muted: rgb(0x858585).into(),
    hover: rgb(0x2a2d2e).into(),
    selected: rgb(0x37373d).into(),
    accent: rgb(0x0e639c).into(),
    on_accent: rgb(0xffffff).into(),
    selection: rgb(0x264f78).into(),
    found: rgb(0x5a4a1f).into(),
    warning: rgb(0xcca700).into(),
    error: rgb(0xf48771).into(),
    working: rgb(0x3fb950).into(),
    idle: rgb(0x6e6e6e).into(),
    link: rgb(0x4daafc).into(),
    chat_mine: rgb(0x2b3d50).into(),
    code_block: rgb(0x181818).into(),
    code_inline: rgb(0x313131).into(),
    icons: [
        0xc09553, 0xe37933, 0xcbcb41, 0x519aba, 0x4fc1d9, 0x8dc149, 0xa074c4, 0xe05561, 0x8f969e,
    ],
    git_modified: rgb(0xe2c08d).into(),
    git_added: rgb(0x81b88b).into(),
    git_untracked: rgb(0x73c991).into(),
    git_deleted: rgb(0xc74e39).into(),
    git_conflicted: rgb(0xe4676b).into(),
    git_ignored: rgb(0x6c6c6c).into(),
    line_changed: rgb(0x2ea043).into(),
    lines_deleted: rgb(0xf85149).into(),
    diff_added: rgb(0x26392b).into(),
    diff_removed: rgb(0x4b1f1f).into(),
    cover: hsla(0., 0., 0., 0.45),
    methods: [0x61affe, 0x49cc90, 0xfca130, 0xf93e3e, 0x50e3c2, 0xb38bf5],
    ansi: [
        0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666,
        0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ]
    .map(|color| rgb(color).into()),
    ansi_faint: [(0, 0x666666), (8, 0x808080)],
    syntax: Syntax {
        comment: 0x6a9955,
        string: 0xce9178,
        number: 0xb5cea8,
        keyword: 0x569cd6,
        control: 0xc586c0,
        function: 0xdcdcaa,
        kind: 0x4ec9b0,
        variable: 0x9cdcfe,
        regex: 0xd16969,
        punctuation: 0x808080,
        link: 0x4e94ce,
    },
});

static LIGHT: LazyLock<Theme> = LazyLock::new(|| Theme {
    // A warm off-white rather than pure white, which glares on a bright
    // screen. Each surface a small step darker than the one it sits on.
    background: rgb(0xf8f8f6).into(),
    sidebar: rgb(0xeeeeeb).into(),
    border: rgb(0xd6d6d2).into(),
    text: rgb(0x2e2e2e).into(),
    text_muted: rgb(0x646464).into(),
    hover: rgb(0xe4e4e0).into(),
    selected: rgb(0xd9dbe3).into(),
    accent: rgb(0x005fb8).into(),
    on_accent: rgb(0xffffff).into(),
    selection: rgb(0xadd6ff).into(),
    found: rgb(0xf8e2a0).into(),
    warning: rgb(0x8e5f00).into(),
    error: rgb(0xb3261e).into(),
    working: rgb(0x1a7f37).into(),
    idle: rgb(0xa0a0a0).into(),
    link: rgb(0x005fb8).into(),
    chat_mine: rgb(0xdce8f5).into(),
    code_block: rgb(0xefefec).into(),
    code_inline: rgb(0xe6e6e2).into(),
    icons: [
        0xa97b2c, 0xc4560f, 0x8a7a00, 0x2f6f9f, 0x0f7f95, 0x4c8a1e, 0x7b4bb0, 0xb3262c, 0x6b7178,
    ],
    git_modified: rgb(0x895503).into(),
    git_added: rgb(0x51720b).into(),
    git_untracked: rgb(0x007100).into(),
    git_deleted: rgb(0xad0707).into(),
    git_conflicted: rgb(0xad0707).into(),
    git_ignored: rgb(0x9a9a9a).into(),
    line_changed: rgb(0x2da44e).into(),
    lines_deleted: rgb(0xd1242f).into(),
    diff_added: rgb(0xdcefd9).into(),
    diff_removed: rgb(0xfad7d4).into(),
    cover: hsla(0., 0., 0., 0.25),
    methods: [0x0b62c4, 0x13804b, 0xa85c00, 0xc4262e, 0x0d7a6f, 0x7a3fc4],
    // Darker than the usual ones where those would not show on white.
    ansi: [
        0x000000, 0xcd3131, 0x107c10, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0xe5e5e5, 0x666666,
        0xcd3131, 0x14a514, 0x7f8300, 0x0451a5, 0xbc05bc, 0x0598bc, 0xffffff,
    ]
    .map(|color| rgb(color).into()),
    ansi_faint: [(7, 0x555555), (15, 0x8a8a8a)],
    syntax: Syntax {
        comment: 0x008000,
        string: 0xa31515,
        number: 0x087e53,
        keyword: 0x0000ff,
        control: 0xaf00db,
        function: 0x795e26,
        kind: 0x24778f,
        variable: 0x001080,
        regex: 0x811f3f,
        punctuation: 0x6b6b6b,
        link: 0x0b62c4,
    },
});

/// Whether the dark colours are the ones in use. One for the whole app:
/// every part of the window reads its colours as it is drawn, so drawing
/// the window again after a change is all it takes.
static IS_DARK: AtomicBool = AtomicBool::new(true);

impl Theme {
    /// The colour of an operation of `method`, in a preview of a spec.
    pub(crate) fn method_color(&self, method: Method) -> Hsla {
        let index = match method {
            Method::Get => 0,
            Method::Post => 1,
            Method::Put => 2,
            Method::Delete => 3,
            Method::Patch => 4,
            _ => 5,
        };
        rgb(self.methods[index]).into()
    }

    /// The colour of text a program asked to have in colour `index` of the
    /// sixteen, on the plain background.
    pub(crate) fn ansi_text(&self, index: u8) -> Hsla {
        match self.ansi_faint.iter().find(|(faint, _)| *faint == index) {
            Some((_, color)) => rgb(*color).into(),
            None => self.ansi[index as usize],
        }
    }
}

/// The colours in use.
pub(crate) fn theme() -> &'static Theme {
    if is_dark() { &DARK } else { &LIGHT }
}

pub(crate) fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

/// Changes the colours in use. The window has to be drawn again to show
/// them.
pub(crate) fn set_dark(dark: bool) {
    IS_DARK.store(dark, Ordering::Relaxed);
}

/// The colour of the icon of a kind of file.
pub(crate) fn icon_color(icon: FileIcon) -> Hsla {
    let index = match icon {
        FileIcon::Folder => 0,
        FileIcon::Rust | FileIcon::Html => 1,
        FileIcon::JavaScript | FileIcon::Json | FileIcon::Lock => 2,
        FileIcon::Python | FileIcon::TypeScript | FileIcon::Css => 3,
        FileIcon::Go | FileIcon::Markdown => 4,
        FileIcon::CSharp | FileIcon::Shell => 5,
        FileIcon::Image => 6,
        FileIcon::Git => 7,
        FileIcon::Config | FileIcon::Text | FileIcon::File => 8,
    };
    rgb(theme().icons[index]).into()
}

/// The colour of a piece of code, by what it is.
pub(crate) fn syntax_color(kind: TokenKind) -> Hsla {
    let syntax = &theme().syntax;
    let color = match kind {
        TokenKind::Comment => syntax.comment,
        TokenKind::String => syntax.string,
        TokenKind::Number => syntax.number,
        TokenKind::Keyword | TokenKind::Tag | TokenKind::Heading | TokenKind::Strong => {
            syntax.keyword
        }
        TokenKind::Control | TokenKind::Emphasis => syntax.control,
        TokenKind::Function => syntax.function,
        TokenKind::Type => syntax.kind,
        TokenKind::Variable | TokenKind::Attribute => syntax.variable,
        TokenKind::Regex => syntax.regex,
        TokenKind::Punctuation => syntax.punctuation,
        TokenKind::Link => syntax.link,
    };
    rgb(color).into()
}
