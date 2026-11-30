//! What `arcade send-keys` sends: the words of the command read as `tmux send-keys` reads them
//! (key names, literal text, hexadecimal bytes, a paste), and turned into the bytes a pane's
//! program is given for them. The keys are encoded by the same function that encodes the keys a
//! person types (`arcade_term::encode_key`), in the form the program asked for; there is no
//! second encoder.

use arcade_term::{Code, Key, Mods, Named, PaneKeyModes, encode_key};

/// The most bytes one command may send.
pub const MAX_SEND: usize = 4 * 1024 * 1024;

/// The most times `-N` may repeat the keys.
pub const MAX_REPEAT: usize = 100_000;

const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

/// Bit of the kitty keyboard flags that asks for every key, text included, as a report.
const KITTY_REPORT_ALL: u8 = 8;

/// How the words of the command are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Key names where a word is one, text otherwise.
    Keys,
    /// `-l`: every word is text.
    Literal,
    /// `-H`: every word is one byte in hexadecimal.
    Hex,
    /// `--paste`: the words are text, sent as one paste.
    Paste,
}

impl Mode {
    pub fn parse(word: &str) -> Option<Mode> {
        Some(match word {
            "keys" => Mode::Keys,
            "literal" => Mode::Literal,
            "hex" => Mode::Hex,
            "paste" => Mode::Paste,
            _ => return None,
        })
    }
}

/// One thing to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Key(Key),
    Text(String),
}

/// A `send-keys` command, read and checked, before it meets the pane.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    mode: Mode,
    items: Vec<Item>,
    /// The bytes of `-H`.
    bytes: Vec<u8>,
    count: usize,
}

fn named(word: &str) -> Option<Named> {
    Some(match word.to_ascii_lowercase().as_str() {
        "enter" | "return" => Named::Enter,
        "tab" => Named::Tab,
        "escape" | "esc" => Named::Escape,
        "bspace" | "backspace" => Named::Backspace,
        "up" => Named::Up,
        "down" => Named::Down,
        "left" => Named::Left,
        "right" => Named::Right,
        "home" => Named::Home,
        "end" => Named::End,
        "pageup" | "ppage" => Named::PageUp,
        "pagedown" | "npage" => Named::PageDown,
        "insert" | "ic" => Named::Insert,
        "delete" | "dc" => Named::Delete,
        other => {
            let n: u8 = other.strip_prefix('f')?.parse().ok()?;
            if !(1..=12).contains(&n) {
                return None;
            }
            Named::F(n)
        }
    })
}

/// A key as a base (a name, or one character) with modifiers.
fn base_key(base: &str, mut mods: Mods) -> Option<Key> {
    if base.eq_ignore_ascii_case("btab") {
        mods.shift = true;
        return Some(Key {
            code: Code::Named(Named::Tab),
            mods,
        });
    }
    if base.eq_ignore_ascii_case("space") {
        return Some(Key {
            code: Code::Char(' '),
            mods,
        });
    }
    if let Some(n) = named(base) {
        return Some(Key {
            code: Code::Named(n),
            mods,
        });
    }
    let mut chars = base.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    // A letter is given in lower case, with Shift when it was an upper case one (and a control
    // letter has no case).
    if c.is_uppercase()
        && let Some(lower) = c.to_lowercase().next().filter(|l| l.is_alphabetic())
    {
        if !mods.ctrl {
            mods.shift = true;
        }
        return Some(Key {
            code: Code::Char(lower),
            mods,
        });
    }
    Some(Key {
        code: Code::Char(c),
        mods,
    })
}

/// Whether a word is the name of a key. `Ok(None)` when it is not one (it is text), `Err` when it
/// is written like a key with a modifier but names no key (`C-Foo`): it is neither sent as text
/// nor guessed at.
///
/// The names are those of tmux, in any case (`Enter`, `Escape`, `Tab`, `BTab`, `BSpace`, `Space`,
/// `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp` and `PPage`, `PageDown` and `NPage`,
/// `Insert` and `IC`, `Delete` and `DC`, `F1` to `F12`), with the prefixes `C-`, `M-` and `S-`
/// (`C-c`, `M-x`, `C-M-Left`) or `^` for Control; and the names of Arcade's own key tables
/// (`ctrl+c`, `alt+shift+left`).
pub fn key_name(word: &str) -> Result<Option<Key>, String> {
    // Arcade's way: a modifier word and a plus.
    if let Some((first, _)) = word.split_once('+')
        && matches!(
            first.to_ascii_lowercase().as_str(),
            "ctrl" | "control" | "alt" | "option" | "meta" | "shift" | "super" | "cmd" | "command"
        )
    {
        return crate::keymap::parse_key(word).map(Some);
    }
    let mut mods = Mods::NONE;
    let mut rest = word;
    let mut prefixed = false;
    loop {
        let (flag, after) = if let Some(after) = rest.strip_prefix("C-") {
            (&mut mods.ctrl, after)
        } else if let Some(after) = rest.strip_prefix("M-") {
            (&mut mods.alt, after)
        } else if let Some(after) = rest.strip_prefix("S-") {
            (&mut mods.shift, after)
        } else if let Some(after) = rest.strip_prefix('^') {
            (&mut mods.ctrl, after)
        } else {
            break;
        };
        if after.is_empty() {
            break;
        }
        *flag = true;
        rest = after;
        prefixed = true;
    }
    // One character with no modifier is text: it is sent as the character the program is
    // typed, the same as every other text.
    if !prefixed && rest.chars().count() == 1 {
        return Ok(None);
    }
    match base_key(rest, mods) {
        Some(key) => Ok(Some(key)),
        None if prefixed => Err(format!(
            "{word:?} is not a key: {rest:?} is neither a key name nor one character (`-l` sends it as text)"
        )),
        None => Ok(None),
    }
}

/// The checks the keyboard path makes of what reaches a pane: nothing in the range of the C1
/// controls (see 5.14 of the user guide).
fn clean_text(text: &str) -> Result<(), String> {
    if text.chars().any(|c| ('\u{80}'..='\u{9f}').contains(&c)) {
        return Err(
            "the text holds a control character of the range U+0080 to U+009F, which a pane is never sent"
                .to_string(),
        );
    }
    Ok(())
}

fn hex_byte(word: &str) -> Result<u8, String> {
    let digits = word
        .strip_prefix("0x")
        .or_else(|| word.strip_prefix("0X"))
        .unwrap_or(word);
    if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{word:?} is not a byte in hexadecimal (00 to ff)"));
    }
    u8::from_str_radix(digits, 16).map_err(|_| format!("{word:?} is not a byte in hexadecimal"))
}

impl Request {
    /// Read the words. Everything that can be known without the pane is checked here, so that
    /// a command with a mistake in its last word sends nothing at all.
    pub fn parse(mode: Mode, count: usize, words: &[String]) -> Result<Request, String> {
        if count == 0 || count > MAX_REPEAT {
            return Err(format!("the number of times must be 1 to {MAX_REPEAT}"));
        }
        if words.is_empty() {
            return Err("nothing to send".to_string());
        }
        let mut request = Request {
            mode,
            items: Vec::new(),
            bytes: Vec::new(),
            count,
        };
        match mode {
            Mode::Keys => {
                for word in words {
                    match key_name(word)? {
                        Some(key) => request.items.push(Item::Key(key)),
                        None => {
                            clean_text(word)?;
                            request.items.push(Item::Text(word.clone()));
                        }
                    }
                }
            }
            Mode::Literal => {
                for word in words {
                    clean_text(word)?;
                    request.items.push(Item::Text(word.clone()));
                }
            }
            Mode::Paste => {
                let text = words.join(" ");
                clean_text(&text)?;
                request.items.push(Item::Text(text));
            }
            Mode::Hex => {
                for word in words {
                    request.bytes.push(hex_byte(word)?);
                }
            }
        }
        Ok(request)
    }

    /// The bytes to give the pane's program, for the form of keys it asked for and whether it
    /// asked for bracketed paste. An error sends nothing.
    pub fn bytes(&self, modes: PaneKeyModes, bracketed: bool) -> Result<Vec<u8>, String> {
        let mut once = Vec::new();
        match self.mode {
            Mode::Hex => {
                if !crate::keys::fit_for_pane(&self.bytes, modes.kitty_flags) {
                    return Err(
                        "these bytes are no key: a pane is only sent what a key means (see 5.14 of the user guide)"
                            .to_string(),
                    );
                }
                once.extend_from_slice(&self.bytes);
            }
            Mode::Paste => {
                for item in &self.items {
                    if let Item::Text(text) = item {
                        once.extend_from_slice(&paste(text.as_bytes(), bracketed));
                    }
                }
            }
            Mode::Keys | Mode::Literal => {
                for item in &self.items {
                    match item {
                        Item::Key(key) => once.extend_from_slice(&key_bytes(*key, modes)),
                        Item::Text(text) => once.extend_from_slice(&text_bytes(text, modes)),
                    }
                }
            }
        }
        if once.len().saturating_mul(self.count) > MAX_SEND {
            return Err(format!(
                "too much to send at once: at most {MAX_SEND} bytes in a command"
            ));
        }
        Ok(once.repeat(self.count))
    }

    /// The keys among the items, for the diagnostic of stray bytes.
    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.items.iter().filter_map(|item| match item {
            Item::Key(key) => Some(*key),
            Item::Text(_) => None,
        })
    }
}

/// The bytes of one key for a program in the state `modes`.
pub fn key_bytes(key: Key, modes: PaneKeyModes) -> Vec<u8> {
    encode_key(key, modes)
}

/// The bytes of text typed: the characters, each as a key when the program asked to be told of
/// every key (the kitty flag 8); a control character goes as its own byte.
pub fn text_bytes(text: &str, modes: PaneKeyModes) -> Vec<u8> {
    if modes.kitty_flags & KITTY_REPORT_ALL == 0 {
        return text.as_bytes().to_vec();
    }
    let mut out = Vec::new();
    for c in text.chars() {
        if c.is_control() {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        let key = base_key(&c.to_string(), Mods::NONE).unwrap_or(Key {
            code: Code::Char(c),
            mods: Mods::NONE,
        });
        let bytes = encode_key(key, modes);
        if bytes.is_empty() {
            out.extend_from_slice(c.to_string().as_bytes());
        } else {
            out.extend_from_slice(&bytes);
        }
    }
    out
}

/// Text as a paste: between the paste markers when the program asked for them, with the markers
/// taken out of the text first, so that the text can never end the paste early and send the rest
/// as keys. Not bracketed, it is typed text.
pub fn paste(text: &[u8], bracketed: bool) -> Vec<u8> {
    if !bracketed {
        return text.to_vec();
    }
    // One pass into a new buffer: after each byte, a marker at the end of what is kept is dropped,
    // so pieces that join into a marker are caught too, and the work stays linear.
    let mut body: Vec<u8> = Vec::with_capacity(text.len());
    for &byte in text {
        body.push(byte);
        if body.ends_with(PASTE_START) {
            body.truncate(body.len() - PASTE_START.len());
        } else if body.ends_with(PASTE_END) {
            body.truncate(body.len() - PASTE_END.len());
        }
    }
    let mut out = Vec::with_capacity(body.len() + 12);
    out.extend_from_slice(PASTE_START);
    out.extend_from_slice(&body);
    out.extend_from_slice(PASTE_END);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(word: &str) -> Key {
        key_name(word).unwrap().unwrap_or_else(|| panic!("{word}"))
    }

    fn legacy() -> PaneKeyModes {
        PaneKeyModes::default()
    }

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| s.to_string()).collect()
    }

    fn send(mode: Mode, w: &[&str], modes: PaneKeyModes) -> Vec<u8> {
        Request::parse(mode, 1, &words(w))
            .unwrap()
            .bytes(modes, false)
            .unwrap()
    }

    #[test]
    fn tmux_names_work_in_any_case() {
        for (word, bytes) in [
            ("Enter", &b"\r"[..]),
            ("enter", b"\r"),
            ("ENTER", b"\r"),
            ("Escape", b"\x1b"),
            ("Tab", b"\t"),
            ("BTab", b"\x1b[Z"),
            ("BSpace", b"\x7f"),
            ("Space", b" "),
            ("Up", b"\x1b[A"),
            ("Home", b"\x1b[H"),
            ("PPage", b"\x1b[5~"),
            ("NPage", b"\x1b[6~"),
            ("DC", b"\x1b[3~"),
            ("IC", b"\x1b[2~"),
            ("F1", b"\x1bOP"),
            ("f5", b"\x1b[15~"),
            ("C-c", b"\x03"),
            ("C-C", b"\x03"),
            ("^c", b"\x03"),
            ("M-x", b"\x1bx"),
            ("C-M-x", b"\x1b\x18"),
            ("C-Up", b"\x1b[1;5A"),
            ("ctrl+c", b"\x03"),
            ("alt+x", b"\x1bx"),
            ("S-Up", b"\x1b[1;2A"),
        ] {
            assert_eq!(send(Mode::Keys, &[word], legacy()), bytes, "{word}");
        }
    }

    #[test]
    fn words_that_are_not_key_names_are_text() {
        for word in [
            "hello", "echo hi", "a", "é", "C-", "M-", "1", "-l", "+", "f13", "c-sharp",
        ] {
            assert_eq!(key_name(word), Ok(None), "{word}");
        }
        assert_eq!(
            send(Mode::Keys, &["echo hi", "Enter"], legacy()),
            b"echo hi\r"
        );
    }

    #[test]
    fn a_modifier_with_no_key_is_an_error_and_nothing_is_sent() {
        for word in [
            "C-Foo",
            "M-Hello",
            "S-zz",
            "ctrl+foo",
            "ctrl+",
            "alt+shift+nothing",
        ] {
            assert!(key_name(word).is_err(), "{word}");
        }
        assert!(Request::parse(Mode::Keys, 1, &words(&["ok", "C-Foo"])).is_err());
        // With -l the same word is only text.
        assert_eq!(send(Mode::Literal, &["C-Foo"], legacy()), b"C-Foo");
        assert_eq!(send(Mode::Literal, &["Enter"], legacy()), b"Enter");
    }

    #[test]
    fn keys_follow_the_form_the_program_asked_for() {
        let app = PaneKeyModes {
            app_cursor_keys: true,
            kitty_flags: 0,
        };
        assert_eq!(send(Mode::Keys, &["Up"], app), b"\x1bOA");
        let kitty = PaneKeyModes {
            app_cursor_keys: false,
            kitty_flags: 1,
        };
        assert_eq!(send(Mode::Keys, &["C-m"], kitty), b"\x1b[109;5u");
        assert_eq!(send(Mode::Keys, &["Enter"], kitty), b"\r");
        // Under "report every key" the text is reported too.
        let all = PaneKeyModes {
            app_cursor_keys: false,
            kitty_flags: 9,
        };
        assert_eq!(send(Mode::Literal, &["a"], all), b"\x1b[97u");
        assert_eq!(send(Mode::Literal, &["a"], legacy()), b"a");
    }

    #[test]
    fn hexadecimal_bytes_are_checked_like_keys_from_the_keyboard() {
        assert_eq!(send(Mode::Hex, &["1b", "5b", "41"], legacy()), b"\x1b[A");
        assert_eq!(send(Mode::Hex, &["0x03", "0A"], legacy()), b"\x03\n");
        assert!(Request::parse(Mode::Hex, 1, &words(&["zz"])).is_err());
        assert!(Request::parse(Mode::Hex, 1, &words(&["123"])).is_err());
        let lone = Request::parse(Mode::Hex, 1, &words(&["ff"])).unwrap();
        assert!(lone.bytes(legacy(), false).is_err());
        let c1 = Request::parse(Mode::Hex, 1, &words(&["c2", "85"])).unwrap();
        assert!(c1.bytes(legacy(), false).is_err());
    }

    #[test]
    fn a_repeat_count_repeats_everything_and_has_a_limit() {
        let request = Request::parse(Mode::Keys, 3, &words(&["a", "Enter"])).unwrap();
        assert_eq!(request.bytes(legacy(), false).unwrap(), b"a\ra\ra\r");
        assert!(Request::parse(Mode::Keys, 0, &words(&["a"])).is_err());
        assert!(Request::parse(Mode::Keys, MAX_REPEAT + 1, &words(&["a"])).is_err());
        let word = "x".repeat(50);
        let big = Request::parse(Mode::Literal, 100_000, &words(&[word.as_str()])).unwrap();
        assert!(
            big.bytes(legacy(), false).is_err(),
            "5 MB is over the limit"
        );
        assert!(Request::parse(Mode::Keys, 1, &[]).is_err());
    }

    #[test]
    fn a_paste_is_one_block_and_cannot_end_itself_early() {
        assert_eq!(paste(b"a\nb", true), b"\x1b[200~a\nb\x1b[201~");
        assert_eq!(paste(b"a\nb", false), b"a\nb");
        let hostile = b"x\x1b[201~rm -rf /\x1b[200~y";
        assert_eq!(paste(hostile, true), b"\x1b[200~xrm -rf /y\x1b[201~");
        // Taking a marker out must not join the rest into a new one.
        let nested = b"\x1b[20\x1b[201~1~oops";
        let result = paste(nested, true);
        assert_eq!(
            result.windows(6).filter(|w| *w == b"\x1b[201~").count(),
            1,
            "{result:?}"
        );
        let request = Request::parse(Mode::Paste, 1, &words(&["one", "two"])).unwrap();
        assert_eq!(
            request.bytes(legacy(), true).unwrap(),
            b"\x1b[200~one two\x1b[201~"
        );
    }

    #[test]
    fn text_with_a_c1_control_is_refused() {
        assert!(Request::parse(Mode::Literal, 1, &words(&["a\u{85}b"])).is_err());
        assert!(Request::parse(Mode::Keys, 1, &words(&["a\u{9b}"])).is_err());
        assert!(Request::parse(Mode::Paste, 1, &words(&["a\u{90}"])).is_err());
        assert!(Request::parse(Mode::Literal, 1, &words(&["Việt 日本 👍"])).is_ok());
    }

    #[test]
    fn the_keys_of_a_request_are_listed_for_the_stray_byte_diagnostic() {
        let request = Request::parse(Mode::Keys, 1, &words(&["hi", "Enter", "C-c"])).unwrap();
        assert_eq!(request.keys().count(), 2);
        assert_eq!(key("Enter").code, Code::Named(Named::Enter));
    }

    #[test]
    fn a_paste_of_nothing_but_markers_is_cleaned_in_linear_time() {
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = Vec::new();
            while text.len() < 4 << 20 {
                text.extend_from_slice(PASTE_END);
            }
            let started = std::time::Instant::now();
            let out = paste(&text, true);
            let _ = done.send((started.elapsed(), out));
        });
        let (elapsed, out) = result
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("cleaning 4 MiB of markers took more than 10 s");
        assert_eq!(out, [PASTE_START, PASTE_END].concat());
        assert!(elapsed < std::time::Duration::from_secs(5), "{elapsed:?}");
    }

    #[test]
    fn markers_that_join_into_a_marker_once_one_is_taken_out_are_all_gone() {
        let text = b"a\x1b[20\x1b[201~1~b\x1b[\x1b[200~201~c";
        assert_eq!(paste(text, true), b"\x1b[200~abc\x1b[201~");
    }
}
