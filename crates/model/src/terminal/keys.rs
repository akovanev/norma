//! What a key press sends to the program in a terminal.

/// The modifier keys held with a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

impl Mods {
    /// The number xterm puts in a sequence for these modifiers, or `None`
    /// with none held.
    fn param(self) -> Option<u8> {
        let bits = u8::from(self.shift) | u8::from(self.alt) << 1 | u8::from(self.ctrl) << 2;
        (bits != 0).then_some(bits + 1)
    }
}

/// What the terminal is like when the key is pressed.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct KeyContext {
    /// The program asked for the arrows as `ESC O A` (DECCKM).
    pub app_cursor: bool,
    /// Alt is the Mac's Option key, which types characters of its own.
    pub mac: bool,
}

/// The bytes for a key press, or `None` if the key means nothing here.
pub(super) fn key_bytes(
    key: &str,
    key_char: Option<&str>,
    mods: Mods,
    context: KeyContext,
) -> Option<Vec<u8>> {
    // Cmd with a key is a command of the app, never text for the program.
    if mods.cmd {
        return None;
    }
    if let Some(bytes) = named_key(key, mods, context) {
        return Some(bytes);
    }
    typed_key(key, key_char, mods, context)
}

/// The bytes for a key that has a name instead of a character.
fn named_key(key: &str, mods: Mods, context: KeyContext) -> Option<Vec<u8>> {
    let simple: &[u8] = match key {
        "enter" => b"\r",
        "escape" => b"\x1b",
        "tab" if mods.shift => return Some(b"\x1b[Z".to_vec()),
        "tab" => b"\t",
        "backspace" if mods.ctrl => b"\x08",
        "backspace" => b"\x7f",
        "space" if mods.ctrl => b"\0",
        "space" => b" ",
        _ => return cursor_key(key, mods, context).or_else(|| numbered_key(key, mods)),
    };
    Some(with_alt(simple, mods))
}

/// `bytes`, after ESC if Alt is held.
fn with_alt(bytes: &[u8], mods: Mods) -> Vec<u8> {
    let mut all = Vec::with_capacity(bytes.len() + 1);
    if mods.alt {
        all.push(0x1b);
    }
    all.extend_from_slice(bytes);
    all
}

/// The arrows, Home, End and F1 to F4: one letter after `ESC [` or `ESC O`.
fn cursor_key(key: &str, mods: Mods, context: KeyContext) -> Option<Vec<u8>> {
    let (letter, function_key) = match key {
        "up" => ('A', false),
        "down" => ('B', false),
        "right" => ('C', false),
        "left" => ('D', false),
        "home" => ('H', false),
        "end" => ('F', false),
        "f1" => ('P', true),
        "f2" => ('Q', true),
        "f3" => ('R', true),
        "f4" => ('S', true),
        _ => return None,
    };
    // Option with an arrow moves by a word in a Mac's shells, which hear
    // that as Alt+B and Alt+F.
    if context.mac && mods.alt && !mods.ctrl && !mods.shift {
        match key {
            "left" => return Some(b"\x1bb".to_vec()),
            "right" => return Some(b"\x1bf".to_vec()),
            _ => {}
        }
    }
    let text = match mods.param() {
        Some(param) => format!("\x1b[1;{param}{letter}"),
        None if function_key || context.app_cursor => format!("\x1bO{letter}"),
        None => format!("\x1b[{letter}"),
    };
    Some(text.into_bytes())
}

/// The keys sent as a number and `~`: Insert, Delete, the page keys and F5
/// to F12.
fn numbered_key(key: &str, mods: Mods) -> Option<Vec<u8>> {
    let number = match key {
        "insert" => 2,
        "delete" => 3,
        "pageup" => 5,
        "pagedown" => 6,
        "f5" => 15,
        "f6" => 17,
        "f7" => 18,
        "f8" => 19,
        "f9" => 20,
        "f10" => 21,
        "f11" => 23,
        "f12" => 24,
        _ => return None,
    };
    let text = match mods.param() {
        Some(param) => format!("\x1b[{number};{param}~"),
        None => format!("\x1b[{number}~"),
    };
    Some(text.into_bytes())
}

/// The bytes for a key that types a character.
fn typed_key(
    key: &str,
    key_char: Option<&str>,
    mods: Mods,
    context: KeyContext,
) -> Option<Vec<u8>> {
    let typed = key_char.filter(|text| !text.is_empty());
    // Ctrl+Alt with a character to type is AltGr, which only types.
    if mods.ctrl
        && mods.alt
        && !context.mac
        && let Some(text) = typed
    {
        return Some(text.as_bytes().to_vec());
    }
    if mods.ctrl {
        let code = single_char(key)
            .and_then(control_code)
            .or_else(|| typed.and_then(single_char).and_then(control_code))?;
        return Some(with_alt(&[code], mods));
    }
    let text = match typed {
        Some(text) => text.to_owned(),
        None => {
            let c = single_char(key)?;
            if mods.shift {
                c.to_uppercase().collect()
            } else {
                c.to_string()
            }
        }
    };
    // On a Mac, Option with a key types a character of its own (`@`, `[`
    // and `{` on many keyboards), and that is what is sent. Only where
    // Option changes nothing does it stand for Alt.
    let option_typed = context.mac && typed.is_some_and(|text| !same_letter(text, key));
    let mods = Mods {
        alt: mods.alt && !option_typed,
        ..mods
    };
    Some(with_alt(text.as_bytes(), mods))
}

/// The only character of `text`, if it has exactly one.
fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

/// Whether `typed` is the character of `key`, in either case.
fn same_letter(typed: &str, key: &str) -> bool {
    typed == key || typed.to_lowercase() == key.to_lowercase()
}

/// The control code Ctrl makes of a character, as xterm does.
fn control_code(c: char) -> Option<u8> {
    let code = match c {
        'a'..='z' => c as u8 - b'a' + 1,
        'A'..='Z' => c as u8 - b'A' + 1,
        '@' | '2' | ' ' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '7' | '/' | '-' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    };
    Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods {
        ctrl: false,
        alt: false,
        shift: false,
        cmd: false,
    };
    const CTRL: Mods = Mods { ctrl: true, ..NONE };
    const ALT: Mods = Mods { alt: true, ..NONE };
    const SHIFT: Mods = Mods {
        shift: true,
        ..NONE
    };
    const CMD: Mods = Mods { cmd: true, ..NONE };

    const PLAIN: KeyContext = KeyContext {
        app_cursor: false,
        mac: false,
    };
    const MAC: KeyContext = KeyContext {
        app_cursor: false,
        mac: true,
    };
    const APP: KeyContext = KeyContext {
        app_cursor: true,
        mac: false,
    };

    fn bytes(key: &str, key_char: Option<&str>, mods: Mods) -> Option<String> {
        bytes_in(key, key_char, mods, PLAIN)
    }

    fn bytes_in(
        key: &str,
        key_char: Option<&str>,
        mods: Mods,
        context: KeyContext,
    ) -> Option<String> {
        key_bytes(key, key_char, mods, context).map(|bytes| String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn a_typed_character_is_sent_as_it_is() {
        assert_eq!(bytes("a", Some("a"), NONE).as_deref(), Some("a"));
        assert_eq!(bytes("a", Some("A"), SHIFT).as_deref(), Some("A"));
        assert_eq!(bytes("é", Some("é"), NONE).as_deref(), Some("é"));
        // Without the text, the name of the key stands in.
        assert_eq!(bytes("a", None, NONE).as_deref(), Some("a"));
        assert_eq!(bytes("a", None, SHIFT).as_deref(), Some("A"));
    }

    #[test]
    fn the_named_keys_send_what_xterm_sends() {
        let table = [
            ("enter", "\r"),
            ("backspace", "\x7f"),
            ("tab", "\t"),
            ("escape", "\x1b"),
            ("space", " "),
            ("up", "\x1b[A"),
            ("down", "\x1b[B"),
            ("right", "\x1b[C"),
            ("left", "\x1b[D"),
            ("home", "\x1b[H"),
            ("end", "\x1b[F"),
            ("insert", "\x1b[2~"),
            ("delete", "\x1b[3~"),
            ("pageup", "\x1b[5~"),
            ("pagedown", "\x1b[6~"),
            ("f1", "\x1bOP"),
            ("f2", "\x1bOQ"),
            ("f3", "\x1bOR"),
            ("f4", "\x1bOS"),
            ("f5", "\x1b[15~"),
            ("f6", "\x1b[17~"),
            ("f7", "\x1b[18~"),
            ("f8", "\x1b[19~"),
            ("f9", "\x1b[20~"),
            ("f10", "\x1b[21~"),
            ("f11", "\x1b[23~"),
            ("f12", "\x1b[24~"),
        ];
        for (key, expected) in table {
            assert_eq!(bytes(key, None, NONE).as_deref(), Some(expected), "{key}");
        }
    }

    #[test]
    fn a_named_key_wins_over_the_text_it_would_type() {
        assert_eq!(bytes("enter", Some("\n"), NONE).as_deref(), Some("\r"));
        assert_eq!(bytes("space", Some(" "), CTRL).as_deref(), Some("\0"));
        assert_eq!(bytes("tab", Some("\t"), SHIFT).as_deref(), Some("\x1b[Z"));
    }

    #[test]
    fn ctrl_makes_control_codes() {
        assert_eq!(bytes("a", None, CTRL).as_deref(), Some("\x01"));
        assert_eq!(bytes("c", Some("c"), CTRL).as_deref(), Some("\x03"));
        assert_eq!(bytes("z", None, CTRL).as_deref(), Some("\x1a"));
        assert_eq!(bytes("[", None, CTRL).as_deref(), Some("\x1b"));
        assert_eq!(bytes("\\", None, CTRL).as_deref(), Some("\x1c"));
        assert_eq!(bytes("]", None, CTRL).as_deref(), Some("\x1d"));
        assert_eq!(bytes("space", None, CTRL).as_deref(), Some("\0"));
        assert_eq!(bytes("backspace", None, CTRL).as_deref(), Some("\x08"));
        // Shift does not change the code.
        let ctrl_shift = Mods {
            shift: true,
            ..CTRL
        };
        assert_eq!(bytes("c", Some("C"), ctrl_shift).as_deref(), Some("\x03"));
        // A key with no control code sends nothing.
        assert_eq!(bytes("1", None, CTRL), None);
    }

    #[test]
    fn alt_sends_escape_first() {
        assert_eq!(bytes("b", Some("b"), ALT).as_deref(), Some("\x1bb"));
        assert_eq!(bytes("b", None, ALT).as_deref(), Some("\x1bb"));
        assert_eq!(bytes("enter", None, ALT).as_deref(), Some("\x1b\r"));
        assert_eq!(bytes("backspace", None, ALT).as_deref(), Some("\x1b\x7f"));
        let ctrl_alt = Mods { alt: true, ..CTRL };
        assert_eq!(bytes("c", None, ctrl_alt).as_deref(), Some("\x1b\x03"));
    }

    #[test]
    fn option_on_a_mac_types_its_own_characters() {
        // Option+8 is `[` on a Danish keyboard.
        assert_eq!(bytes_in("8", Some("["), ALT, MAC).as_deref(), Some("["));
        assert_eq!(bytes_in("b", Some("∫"), ALT, MAC).as_deref(), Some("∫"));
        // Where it types nothing of its own it is Alt.
        assert_eq!(bytes_in("b", None, ALT, MAC).as_deref(), Some("\x1bb"));
        assert_eq!(bytes_in("b", Some("b"), ALT, MAC).as_deref(), Some("\x1bb"));
        // Elsewhere Alt is always Alt.
        assert_eq!(bytes("8", Some("["), ALT).as_deref(), Some("\x1b["));
    }

    #[test]
    fn option_with_an_arrow_moves_by_a_word_on_a_mac() {
        assert_eq!(bytes_in("left", None, ALT, MAC).as_deref(), Some("\x1bb"));
        assert_eq!(bytes_in("right", None, ALT, MAC).as_deref(), Some("\x1bf"));
        assert_eq!(bytes_in("up", None, ALT, MAC).as_deref(), Some("\x1b[1;3A"));
        assert_eq!(bytes("left", None, ALT).as_deref(), Some("\x1b[1;3D"));
    }

    #[test]
    fn alt_gr_only_types() {
        let alt_gr = Mods { alt: true, ..CTRL };
        assert_eq!(bytes("q", Some("@"), alt_gr).as_deref(), Some("@"));
    }

    #[test]
    fn the_arrows_follow_application_cursor_mode() {
        assert_eq!(bytes_in("up", None, NONE, APP).as_deref(), Some("\x1bOA"));
        assert_eq!(bytes_in("left", None, NONE, APP).as_deref(), Some("\x1bOD"));
        assert_eq!(bytes_in("home", None, NONE, APP).as_deref(), Some("\x1bOH"));
        assert_eq!(bytes_in("end", None, NONE, APP).as_deref(), Some("\x1bOF"));
        // With a modifier the sequence is the same in both modes.
        assert_eq!(
            bytes_in("up", None, CTRL, APP).as_deref(),
            Some("\x1b[1;5A")
        );
        // The numbered keys do not change.
        assert_eq!(
            bytes_in("delete", None, NONE, APP).as_deref(),
            Some("\x1b[3~")
        );
    }

    #[test]
    fn modifiers_on_arrows_and_function_keys_are_numbered() {
        assert_eq!(bytes("right", None, CTRL).as_deref(), Some("\x1b[1;5C"));
        assert_eq!(bytes("left", None, SHIFT).as_deref(), Some("\x1b[1;2D"));
        assert_eq!(bytes("up", None, ALT).as_deref(), Some("\x1b[1;3A"));
        let ctrl_shift = Mods {
            shift: true,
            ..CTRL
        };
        assert_eq!(bytes("end", None, ctrl_shift).as_deref(), Some("\x1b[1;6F"));
        assert_eq!(bytes("f1", None, SHIFT).as_deref(), Some("\x1b[1;2P"));
        assert_eq!(bytes("f5", None, CTRL).as_deref(), Some("\x1b[15;5~"));
        assert_eq!(bytes("delete", None, CTRL).as_deref(), Some("\x1b[3;5~"));
        assert_eq!(bytes("pageup", None, SHIFT).as_deref(), Some("\x1b[5;2~"));
    }

    #[test]
    fn keys_that_mean_nothing_send_nothing() {
        assert_eq!(bytes("c", Some("c"), CMD), None);
        assert_eq!(bytes("up", None, CMD), None);
        assert_eq!(bytes("shift", None, SHIFT), None);
        assert_eq!(bytes("capslock", None, NONE), None);
        assert_eq!(bytes("f13", None, NONE), None);
    }
}
