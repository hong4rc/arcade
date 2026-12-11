//! The key tables: which key runs which command.
//!
//! Four tables (`direct`, `prefix`, `copy`, `list`) map a key to a named command. Nothing in the
//! code that handles keys knows a particular key; the defaults are built here from a few
//! settings (the prefix key, the modifier of the direct table, the four movement characters),
//! and every binding can be replaced the same way.

use std::collections::HashMap;
use std::time::Duration;

use arcade_term::{Code, Key, Mods, Named};

use crate::layout::Direction;

/// The settings the default tables are built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeysConfig {
    /// The key that starts the prefix table.
    pub prefix: Key,
    /// The modifier of every binding in the direct table; `None` turns that table off.
    pub direct_modifier: Option<Mods>,
    /// The movement keys: left, down, up, right.
    pub nav: [char; 4],
    /// How long the prefix table stays active after a repeatable binding.
    pub repeat_window: Duration,
    /// The line of key hints replaces the status bar after the prefix and while the prefix's
    /// modifier is held.
    pub hint: bool,
}

impl Default for KeysConfig {
    fn default() -> Self {
        KeysConfig {
            prefix: Key {
                code: Code::Char('m'),
                mods: Mods {
                    ctrl: true,
                    ..Mods::NONE
                },
            },
            direct_modifier: Some(Mods {
                alt: true,
                ctrl: true,
                ..Mods::NONE
            }),
            nav: ['h', 'j', 'k', 'l'],
            repeat_window: Duration::from_millis(600),
            hint: false,
        }
    }
}

/// What a key does: a command with its arguments, and whether the prefix table stays active
/// for the repeat window afterwards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub command: String,
    pub args: Vec<String>,
    pub repeat: bool,
}

pub type Table = HashMap<Key, Binding>;

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    pub direct: Table,
    pub prefix: Table,
    pub copy: Table,
    pub list: Table,
}

/// The key as it is looked up. A shifted symbol is the same key whether the host sent the
/// symbol (`>`) or the base key with Shift (`.` and Shift), and a letter is its lower case
/// with Shift. (The symbols are those of the US layout, which is what terminals report.)
pub fn normalize(key: Key) -> Key {
    let Code::Char(c) = key.code else {
        return key;
    };
    let base = match c {
        '!' => '1',
        '@' => '2',
        '#' => '3',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        ')' => '0',
        '_' => '-',
        '+' => '=',
        '{' => '[',
        '}' => ']',
        '|' => '\\',
        ':' => ';',
        '"' => '\'',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        '~' => '`',
        c if c.is_uppercase() => match c.to_lowercase().next().filter(|l| l.is_alphabetic()) {
            Some(lower) => lower,
            None => return key,
        },
        _ => return key,
    };
    Key {
        code: Code::Char(base),
        mods: Mods {
            shift: true,
            ..key.mods
        },
    }
}

fn named_key(name: &str) -> Option<Named> {
    Some(match name {
        "enter" | "return" => Named::Enter,
        "tab" => Named::Tab,
        "esc" | "escape" => Named::Escape,
        "backspace" => Named::Backspace,
        "up" => Named::Up,
        "down" => Named::Down,
        "left" => Named::Left,
        "right" => Named::Right,
        "home" => Named::Home,
        "end" => Named::End,
        "pageup" => Named::PageUp,
        "pagedown" => Named::PageDown,
        "insert" => Named::Insert,
        "delete" => Named::Delete,
        other => {
            let n: u8 = other.strip_prefix('f')?.parse().ok()?;
            if !(1..=12).contains(&n) {
                return None;
            }
            Named::F(n)
        }
    })
}

/// Read a key written as text: `a`, `H`, `>`, `ctrl+a`, `alt+shift+left`, `space`, `f5`.
/// The result is in the form [`normalize`] gives.
pub fn parse_key(text: &str) -> Result<Key, String> {
    let mut mods = Mods::NONE;
    let mut rest = text;
    // A modifier is a word followed by `+`; the key itself may be `+`.
    while let Some((word, after)) = rest.split_once('+') {
        if after.is_empty() {
            break;
        }
        match word.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods.ctrl = true,
            "alt" | "option" | "meta" => mods.alt = true,
            "shift" => mods.shift = true,
            "super" | "cmd" | "command" => mods.super_key = true,
            _ => return Err(format!("unknown modifier \"{word}\" in key \"{text}\"")),
        }
        rest = after;
    }
    let code = if rest.chars().count() == 1 {
        let c = rest.chars().next().unwrap_or(' ');
        if c.is_uppercase() {
            mods.shift = true;
            Code::Char(c.to_lowercase().next().unwrap_or(c))
        } else {
            Code::Char(c)
        }
    } else if rest.eq_ignore_ascii_case("space") {
        Code::Char(' ')
    } else if let Some(named) = named_key(&rest.to_ascii_lowercase()) {
        Code::Named(named)
    } else {
        return Err(format!("unknown key \"{rest}\" in \"{text}\""));
    };
    Ok(normalize(Key { code, mods }))
}

/// The words for a key, as `parse_key` reads them.
/// The key as a person would say it: what was typed (`?`, `A`, `|`) for a shifted symbol or
/// letter, and `key_name` for the rest. The symbols are those of the US layout, as in `normalize`.
/// One word of the hint line: the commands whose keys are shown, and what to call them.
const HINT_ITEMS: &[(&[&str], &str)] = &[
    (&["pane.split-right", "pane.split-down"], "split"),
    (
        &[
            "pane.focus-left",
            "pane.focus-down",
            "pane.focus-up",
            "pane.focus-right",
        ],
        "focus",
    ),
    (
        &[
            "pane.resize-left",
            "pane.resize-down",
            "pane.resize-up",
            "pane.resize-right",
        ],
        "size",
    ),
    (&["window.new"], "new"),
    (&["window.select"], "win"),
    (&["tree.open"], "tree"),
    (&["notification.list"], "notes"),
    (&["pane.zoom"], "zoom"),
    (&["copy.enter"], "copy"),
];

/// The key of `table` that runs `command` (with `arg` when given), as a person types it. A key
/// without modifiers comes first, then the shortest name.
fn hint_key(table: &Table, command: &str, arg: Option<&str>) -> Option<String> {
    let mut found: Vec<(bool, String)> = table
        .iter()
        .filter(|(_, b)| {
            b.command == command
                && match arg {
                    Some(a) => b.args.len() == 1 && b.args[0] == a,
                    None => b.args.is_empty(),
                }
        })
        .map(|(k, _)| {
            let plain_key = !k.mods.ctrl && !k.mods.alt && !k.mods.super_key;
            (!plain_key, typed_name(*k))
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1.chars().count(), &a.1).cmp(&(b.0, b.1.chars().count(), &b.1)));
    found.into_iter().next().map(|(_, name)| name)
}

/// The keys of one item of the hint line, or `None` when one of its commands has no key.
fn hint_keys(table: &Table, commands: &[&str]) -> Option<String> {
    if commands == ["window.select"] {
        let digits: Vec<u32> = (1..=9u32)
            .filter(|n| hint_key(table, "window.select", Some(&n.to_string())).is_some())
            .collect();
        let (first, last) = (digits.first()?, digits.last()?);
        return Some(if digits.len() == 1 {
            first.to_string()
        } else {
            format!("{first}-{last}")
        });
    }
    let keys: Vec<String> = commands
        .iter()
        .map(|c| hint_key(table, c, None))
        .collect::<Option<_>>()?;
    // Single characters run together (`hnei`); longer names (`left`) are told apart by spaces.
    let sep = if keys.iter().all(|k| k.chars().count() == 1) && commands.len() > 2 {
        ""
    } else {
        " "
    };
    Some(keys.join(sep))
}

/// The keys of the floating list as its box tells them, taken from the `list` table so that a
/// rebound key shows as it is bound now. A key that has no binding is `None` and left out.
#[derive(Clone, Debug, Default)]
pub struct ListKeys {
    pub up: Option<String>,
    pub down: Option<String>,
    pub left: Option<String>,
    pub right: Option<String>,
    pub lift: Option<String>,
    pub select: Option<String>,
    pub cancel: Option<String>,
    pub filter_clear: Option<String>,
    pub clear: Option<String>,
    pub new: Option<String>,
    pub copy: Option<String>,
}

impl ListKeys {
    pub fn new(table: &Table) -> ListKeys {
        let key = |command: &str| hint_key(table, command, None);
        ListKeys {
            up: key("list.up"),
            down: key("list.down"),
            left: key("list.left"),
            right: key("list.right"),
            lift: key("list.lift"),
            select: key("list.select"),
            cancel: key("list.cancel"),
            filter_clear: key("list.filter-clear"),
            clear: key("list.clear"),
            new: key("list.new"),
            copy: key("list.copy"),
        }
    }
}

/// The line shown while a swap waits for its direction: which keys say it.
pub fn swap_hint_line(table: &Table, width: usize) -> String {
    let keys = hint_keys(
        table,
        &[
            "pane.focus-left",
            "pane.focus-down",
            "pane.focus-up",
            "pane.focus-right",
        ],
    )
    .unwrap_or_default();
    let line = format!(" swap with the pane to the: {keys}  (Esc cancels)");
    line.chars().take(width).collect()
}

/// The hint that takes the place of the status bar after the prefix: the commonly used keys of
/// `table` in a fixed order, cut from the end to fit in `width` cells, always ending with the key
/// that lists every key. Taken from the table, so a rebound key shows as it is bound now.
pub fn hint_line(table: &Table, width: usize, notes_first: bool) -> String {
    let last = hint_key(table, "keys.list", None).map(|k| format!("{k} all keys"));
    let mut items: Vec<String> = HINT_ITEMS
        .iter()
        .filter_map(|(commands, label)| {
            hint_keys(table, commands).map(|keys| format!("{keys} {label}"))
        })
        .collect();
    // Notifications of other sessions are waiting (the counter is on the bar): the key of the
    // list that tells where they are goes first, so a narrow line keeps it.
    if notes_first && let Some(at) = items.iter().position(|i| i.ends_with(" notes")) {
        let notes = items.remove(at);
        items.insert(0, notes);
    }
    let join = |count: usize| {
        let mut parts: Vec<&str> = items.iter().take(count).map(String::as_str).collect();
        if let Some(last) = &last {
            parts.push(last);
        }
        format!(" {}", parts.join("  "))
    };
    for count in (0..=items.len()).rev() {
        let line = join(count);
        if line.chars().count() <= width {
            return line;
        }
    }
    // Not even the last item fits: what fits of it.
    join(0).chars().take(width).collect()
}

pub fn typed_name(key: Key) -> String {
    let only_shift = key.mods.shift && !key.mods.ctrl && !key.mods.alt && !key.mods.super_key;
    if let (true, Code::Char(c)) = (only_shift, key.code) {
        let symbol = match c {
            '1' => Some('!'),
            '2' => Some('@'),
            '3' => Some('#'),
            '4' => Some('$'),
            '5' => Some('%'),
            '6' => Some('^'),
            '7' => Some('&'),
            '8' => Some('*'),
            '9' => Some('('),
            '0' => Some(')'),
            '-' => Some('_'),
            '=' => Some('+'),
            '[' => Some('{'),
            ']' => Some('}'),
            '\\' => Some('|'),
            ';' => Some(':'),
            '\'' => Some('"'),
            ',' => Some('<'),
            '.' => Some('>'),
            '/' => Some('?'),
            '`' => Some('~'),
            c if c.is_lowercase() => c.to_uppercase().next(),
            _ => None,
        };
        if let Some(symbol) = symbol {
            return symbol.to_string();
        }
    }
    key_name(key)
}

/// The modifiers as words joined by `+` (`ctrl+alt`).
pub fn mods_name(mods: Mods) -> String {
    [
        (mods.ctrl, "ctrl"),
        (mods.alt, "alt"),
        (mods.super_key, "super"),
        (mods.shift, "shift"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, word)| *word)
    .collect::<Vec<_>>()
    .join("+")
}

pub fn key_name(key: Key) -> String {
    let mut out = String::new();
    for (on, word) in [
        (key.mods.ctrl, "ctrl+"),
        (key.mods.alt, "alt+"),
        (key.mods.super_key, "super+"),
        (key.mods.shift, "shift+"),
    ] {
        if on {
            out.push_str(word);
        }
    }
    match key.code {
        Code::Char(' ') => out.push_str("space"),
        Code::Char(c) => out.push(c),
        Code::Named(n) => out.push_str(&match n {
            Named::Enter => "enter".to_string(),
            Named::Tab => "tab".to_string(),
            Named::Escape => "esc".to_string(),
            Named::Backspace => "backspace".to_string(),
            Named::Up => "up".to_string(),
            Named::Down => "down".to_string(),
            Named::Left => "left".to_string(),
            Named::Right => "right".to_string(),
            Named::Home => "home".to_string(),
            Named::End => "end".to_string(),
            Named::PageUp => "pageup".to_string(),
            Named::PageDown => "pagedown".to_string(),
            Named::Insert => "insert".to_string(),
            Named::Delete => "delete".to_string(),
            Named::F(n) => format!("f{n}"),
        }),
    }
    out
}

const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Down,
    Direction::Up,
    Direction::Right,
];

fn direction_word(d: Direction) -> &'static str {
    match d {
        Direction::Left => "left",
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::Right => "right",
    }
}

fn arrow(d: Direction) -> Named {
    match d {
        Direction::Left => Named::Left,
        Direction::Down => Named::Down,
        Direction::Up => Named::Up,
        Direction::Right => Named::Right,
    }
}

/// The two ways to say a direction: its movement character and its arrow.
fn direction_codes(config: &KeysConfig, index: usize) -> [Code; 2] {
    [
        Code::Char(config.nav[index]),
        Code::Named(arrow(DIRECTIONS[index])),
    ]
}

fn bind(table: &mut Table, key: Key, command: &str, args: &[&str], repeat: bool) {
    table.insert(
        normalize(key),
        Binding {
            command: command.to_string(),
            args: args.iter().map(|a| (*a).to_string()).collect(),
            repeat,
        },
    );
}

fn plain(code: Code) -> Key {
    Key {
        code,
        mods: Mods::NONE,
    }
}

fn ch(c: char) -> Key {
    plain(Code::Char(c))
}

fn with_shift(mut key: Key) -> Key {
    key.mods.shift = true;
    key
}

fn with_mods(key: Key, mods: Mods) -> Key {
    Key {
        code: key.code,
        mods: Mods {
            shift: key.mods.shift || mods.shift,
            alt: key.mods.alt || mods.alt,
            ctrl: key.mods.ctrl || mods.ctrl,
            super_key: key.mods.super_key || mods.super_key,
        },
    }
}

impl Keymap {
    /// The tables Arcade starts with, for these settings.
    pub fn defaults(config: &KeysConfig) -> Keymap {
        let mut map = Keymap::default();
        map.fill_direct(config);
        map.fill_prefix(config);
        map.fill_list(config);
        map.fill_copy(config);
        map
    }

    fn fill_direct(&mut self, config: &KeysConfig) {
        let Some(m) = config.direct_modifier else {
            return;
        };
        let t = &mut self.direct;
        for (i, d) in DIRECTIONS.iter().enumerate() {
            for code in direction_codes(config, i) {
                let key = with_mods(plain(code), m);
                bind(
                    t,
                    key,
                    &format!("pane.focus-{}", direction_word(*d)),
                    &[],
                    false,
                );
                bind(
                    t,
                    with_shift(key),
                    &format!("pane.resize-{}", direction_word(*d)),
                    &[],
                    false,
                );
            }
        }
        for n in 1..=9u32 {
            let digit = char::from_digit(n, 10).unwrap_or('1');
            bind(
                t,
                with_mods(ch(digit), m),
                "window.select",
                &[&n.to_string()],
                false,
            );
        }
        bind(t, with_mods(ch(','), m), "window.previous", &[], false);
        bind(t, with_mods(ch('.'), m), "window.next", &[], false);
        bind(t, with_mods(ch('o'), m), "pane.focus-last", &[], false);
        bind(t, with_mods(ch('g'), m), "arcade.lock", &[], false);
        bind(t, with_mods(ch('a'), m), "notification.next", &[], false);
    }

    fn fill_prefix(&mut self, config: &KeysConfig) {
        let t = &mut self.prefix;
        for (i, d) in DIRECTIONS.iter().enumerate() {
            for code in direction_codes(config, i) {
                bind(
                    t,
                    plain(code),
                    &format!("pane.focus-{}", direction_word(*d)),
                    &[],
                    true,
                );
                bind(
                    t,
                    with_shift(plain(code)),
                    &format!("pane.resize-{}", direction_word(*d)),
                    &[],
                    true,
                );
            }
        }
        bind(t, ch('S'), "pane.swap-mode", &[], false);
        bind(t, ch('|'), "pane.split-right", &[], false);
        bind(t, ch('-'), "pane.split-down", &[], false);
        bind(t, ch(';'), "pane.focus-last", &[], false);
        bind(t, ch('z'), "pane.zoom", &[], false);
        bind(t, ch('Z'), "pane.zen", &[], false);
        bind(t, ch('o'), "pane.copy-info", &[], false);
        bind(t, ch('Q'), "pane.display-numbers", &[], false);
        bind(t, ch('x'), "pane.close", &[], false);
        bind(t, ch('!'), "pane.break", &[], false);
        bind(t, ch(' '), "window.layout-next", &[], true);
        bind(t, ch('='), "window.layout-even", &[], false);
        bind(t, ch('B'), "window.broadcast", &[], false);
        bind(t, ch('c'), "window.new", &[], false);
        for n in 1..=9u32 {
            let digit = char::from_digit(n, 10).unwrap_or('1');
            bind(t, ch(digit), "window.select", &[&n.to_string()], false);
        }
        bind(t, plain(Code::Named(Named::Tab)), "window.last", &[], false);
        bind(t, ch('u'), "window.next", &[], true);
        bind(t, ch('y'), "window.previous", &[], true);
        bind(t, ch('<'), "window.move-left", &[], true);
        bind(t, ch('>'), "window.move-right", &[], true);
        bind(t, ch(','), "window.rename", &[], false);
        bind(t, ch('$'), "session.rename", &[], false);
        bind(t, ch('C'), "session.new", &[], false);
        bind(t, ch('w'), "window.list", &[], false);
        bind(t, ch('s'), "session.list", &[], false);
        bind(t, ch('t'), "tree.open", &[], false);
        bind(t, ch('m'), "pane.move", &[], false);
        bind(t, ch('M'), "window.move", &[], false);
        bind(t, ch('a'), "notification.list", &[], false);
        bind(t, ch('A'), "notification.clear-all", &[], false);
        bind(t, ch('Y'), "copy.last-output", &[], false);
        bind(t, ch('q'), "notification.clear", &[], false);
        bind(t, ch('['), "copy.enter", &[], false);
        bind(t, ch(']'), "pane.paste", &[], false);
        bind(t, ch('b'), "buffer.list", &[], false);
        bind(t, ch('P'), "popup.close", &[], false);
        bind(t, ch('.'), "popup.toggle", &[], false);
        bind(t, ch(':'), "command.list", &[], false);
        bind(t, ch('?'), "keys.list", &[], false);
        bind(t, ch('d'), "session.detach", &[], false);
        bind(t, ch('g'), "arcade.lock", &[], false);
        bind(t, ch('r'), "arcade.reload-config", &[], false);
        bind(t, ch('R'), "arcade.redraw", &[], false);
    }

    fn fill_list(&mut self, _config: &KeysConfig) {
        let t = &mut self.list;
        // Letters go into the filter box, so the keys of the list are not letters: the arrows,
        // and Ctrl+p and Ctrl+n as the other way up and down.
        let ctrl = |c: char| Key {
            code: Code::Char(c),
            mods: Mods {
                ctrl: true,
                ..Mods::NONE
            },
        };
        bind(
            t,
            plain(Code::Named(arrow(DIRECTIONS[2]))),
            "list.up",
            &[],
            false,
        );
        bind(
            t,
            plain(Code::Named(arrow(DIRECTIONS[1]))),
            "list.down",
            &[],
            false,
        );
        bind(t, ctrl('p'), "list.up", &[], false);
        bind(t, ctrl('n'), "list.down", &[], false);
        bind(
            t,
            plain(Code::Named(Named::Enter)),
            "list.select",
            &[],
            false,
        );
        bind(
            t,
            plain(Code::Named(Named::Escape)),
            "list.cancel",
            &[],
            false,
        );
        bind(
            t,
            plain(Code::Named(Named::Backspace)),
            "list.filter-delete",
            &[],
            false,
        );
        bind(t, ctrl('u'), "list.filter-clear", &[], false);
        // Only the tree uses these three; in the other lists they are not bound to anything, and
        // a space is typed into the filter.
        bind(
            t,
            plain(Code::Named(arrow(DIRECTIONS[0]))),
            "list.left",
            &[],
            false,
        );
        bind(
            t,
            plain(Code::Named(arrow(DIRECTIONS[3]))),
            "list.right",
            &[],
            false,
        );
        bind(t, plain(Code::Char(' ')), "list.lift", &[], false);
        // Only the list of notifications uses this one.
        bind(
            t,
            plain(Code::Named(Named::Delete)),
            "list.clear",
            &[],
            false,
        );
        // Only the list of sessions uses this one; in the other lists a `+` is typed.
        bind(t, ch('+'), "list.new", &[], false);
        // Only the list of buffers uses this one.
        bind(t, ctrl('y'), "list.copy", &[], false);
    }

    fn fill_copy(&mut self, config: &KeysConfig) {
        let t = &mut self.copy;
        // The four movement characters always move, so a default that would take one of them
        // (in either case) moves to the key given after it, or goes without a key.
        let nav = |c: char| config.nav.contains(&c.to_ascii_lowercase());
        let place = |t: &mut Table, key: char, fallback: Option<char>, command: &str| {
            let chosen = if nav(key) {
                fallback.filter(|f| !nav(*f))
            } else {
                Some(key)
            };
            if let Some(c) = chosen {
                bind(t, ch(c), command, &[], false);
            }
        };
        place(t, 'w', None, "copy.word-next");
        place(t, 'b', None, "copy.word-back");
        place(t, 'e', Some('j'), "copy.word-end");
        place(t, '0', None, "copy.line-start");
        place(t, '^', None, "copy.line-first-char");
        place(t, '$', None, "copy.line-end");
        place(t, 'g', None, "copy.top");
        place(t, 'G', None, "copy.bottom");
        place(t, '/', None, "copy.search-forward");
        place(t, '?', None, "copy.search-backward");
        place(t, 'n', Some('k'), "copy.search-next");
        place(t, 'N', Some('K'), "copy.search-previous");
        place(t, 'v', None, "copy.select-char");
        place(t, 'V', None, "copy.select-line");
        place(t, 'y', None, "copy.yank");
        place(t, 'Y', None, "copy.yank-stay");
        place(t, 'o', None, "copy.open-link");
        place(t, 's', None, "copy.jump");
        place(t, '[', None, "copy.prompt-previous");
        place(t, ']', None, "copy.prompt-next");
        place(t, 'O', None, "copy.select-output");
        place(t, 'q', None, "copy.exit");
        let ctrl = |c: char| Key {
            code: Code::Char(c),
            mods: Mods {
                ctrl: true,
                ..Mods::NONE
            },
        };
        bind(t, ctrl('u'), "copy.half-page-up", &[], false);
        bind(t, ctrl('d'), "copy.half-page-down", &[], false);
        bind(t, ctrl('b'), "copy.page-up", &[], false);
        bind(t, ctrl('f'), "copy.page-down", &[], false);
        bind(t, ctrl('v'), "copy.rectangle-toggle", &[], false);
        bind(
            t,
            plain(Code::Named(Named::PageUp)),
            "copy.page-up",
            &[],
            false,
        );
        bind(
            t,
            plain(Code::Named(Named::PageDown)),
            "copy.page-down",
            &[],
            false,
        );
        bind(
            t,
            plain(Code::Named(Named::Escape)),
            "copy.cancel",
            &[],
            false,
        );
        // The one key that always gets out, with a selection or without; nothing is copied.
        bind(t, plain(Code::Named(Named::Enter)), "copy.exit", &[], false);
        // The movement keys last, so that nothing above can have taken one.
        for (index, command) in [
            (0, "copy.left"),
            (1, "copy.down"),
            (2, "copy.up"),
            (3, "copy.right"),
        ] {
            for code in direction_codes(config, index) {
                bind(t, plain(code), command, &[], false);
            }
        }
    }

    /// The binding of `key` in `table`.
    pub fn get(table: &Table, key: Key) -> Option<&Binding> {
        table.get(&normalize(key))
    }

    /// Whether some key in the direct table unlocks (and locks).
    pub fn has_lock_key(&self) -> bool {
        self.direct.values().any(|b| b.command == "arcade.lock")
    }
}

#[cfg(test)]
mod tests {

    fn default_map() -> Keymap {
        Keymap::defaults(&KeysConfig::default())
    }

    #[test]
    fn the_hint_line_names_the_common_keys_and_ends_with_the_key_list() {
        let line = hint_line(&default_map().prefix, 200, false);
        assert_eq!(
            line,
            " | - split  hjkl focus  HJKL size  c new  1-9 win  t tree  a notes  z zoom  [ copy  ? all keys"
        );
    }

    #[test]
    fn a_narrow_hint_line_is_cut_from_the_end_but_keeps_the_key_list() {
        for width in [20usize, 40, 60, 79] {
            let line = hint_line(&default_map().prefix, width, false);
            assert!(line.chars().count() <= width, "{width}: {line}");
            assert!(line.ends_with("? all keys"), "{width}: {line}");
            if width >= 30 {
                assert!(line.starts_with(" | - split"), "{width}: {line}");
            }
        }
        assert!(hint_line(&default_map().prefix, 12, false).chars().count() <= 12);
    }

    #[test]
    fn the_hint_line_follows_a_rebound_key() {
        let mut map = default_map();
        let zoom = Key {
            code: Code::Char('z'),
            mods: Mods::NONE,
        };
        map.prefix.remove(&zoom);
        let new_zoom = Key {
            code: Code::Char('b'),
            mods: Mods::NONE,
        };
        bind(&mut map.prefix, new_zoom, "pane.zoom", &[], false);
        let line = hint_line(&map.prefix, 200, false);
        assert!(line.contains("b zoom"), "{line}");
        assert!(!line.contains("z zoom"), "{line}");
        // A command with no key at all is left out.
        map.prefix.remove(&new_zoom);
        assert!(!hint_line(&map.prefix, 200, false).contains("zoom"));
    }

    #[test]
    fn the_hint_line_uses_the_movement_letters_of_the_configuration() {
        let config = KeysConfig {
            nav: ['h', 'n', 'e', 'i'],
            ..KeysConfig::default()
        };
        let line = hint_line(&Keymap::defaults(&config).prefix, 200, false);
        assert!(
            line.contains("hnei focus") && line.contains("HNEI size"),
            "{line}"
        );
    }
    use super::*;

    fn k(text: &str) -> Key {
        parse_key(text).unwrap()
    }

    /// Cmd is for the terminal window (Ghostty has its own keys on it): no key Arcade binds by
    /// default, and not its prefix key, uses it.
    #[test]
    fn no_default_key_uses_super() {
        let config = KeysConfig::default();
        assert!(!config.prefix.mods.super_key);
        let map = Keymap::defaults(&config);
        for (name, table) in [
            ("direct", &map.direct),
            ("prefix", &map.prefix),
            ("copy", &map.copy),
            ("list", &map.list),
        ] {
            assert!(!table.is_empty(), "{name}");
            for key in table.keys() {
                assert!(!key.mods.super_key, "{name}: {key:?}");
            }
        }
    }

    #[test]
    fn keys_are_read_from_words() {
        assert_eq!(
            k("ctrl+a"),
            Key {
                code: Code::Char('a'),
                mods: Mods {
                    ctrl: true,
                    ..Mods::NONE
                }
            }
        );
        assert_eq!(k("H"), k("shift+h"));
        assert_eq!(k(">"), k("shift+."));
        assert!(k("alt+shift+left").mods.shift);
        assert_eq!(k("space").code, Code::Char(' '));
        assert_eq!(k("f5").code, Code::Named(Named::F(5)));
        assert!(parse_key("hyper+a").is_err());
        assert!(parse_key("nonsense").is_err());
        assert_eq!(key_name(k("ctrl+alt+left")), "ctrl+alt+left");
    }

    #[test]
    fn a_shifted_symbol_is_one_key_in_both_forms() {
        let as_symbol = normalize(plain(Code::Char('>')));
        let as_base = normalize(with_shift(plain(Code::Char('.'))));
        assert_eq!(as_symbol, as_base);
    }

    #[test]
    fn the_defaults_follow_the_settings() {
        let config = KeysConfig {
            nav: ['h', 'n', 'e', 'i'],
            direct_modifier: Some(Mods {
                ctrl: true,
                alt: true,
                ..Mods::NONE
            }),
            ..KeysConfig::default()
        };
        let map = Keymap::defaults(&config);
        let focus_down = Keymap::get(&map.direct, k("ctrl+alt+n")).unwrap();
        assert_eq!(focus_down.command, "pane.focus-down");
        assert!(Keymap::get(&map.direct, k("alt+n")).is_none());
        assert_eq!(
            Keymap::get(&map.prefix, k("N")).unwrap().command,
            "pane.resize-down"
        );
        assert!(Keymap::get(&map.prefix, k("N")).unwrap().repeat);
        assert_eq!(
            Keymap::get(&map.prefix, k(">")).unwrap().command,
            "window.move-right"
        );
        assert!(map.has_lock_key());
        let off = Keymap::defaults(&KeysConfig {
            direct_modifier: None,
            ..KeysConfig::default()
        });
        assert!(off.direct.is_empty());
        assert!(!off.has_lock_key());
    }

    #[test]
    fn every_default_command_is_a_known_command() {
        let map = Keymap::defaults(&KeysConfig::default());
        for table in [&map.direct, &map.prefix] {
            for (key, b) in table {
                assert!(
                    crate::commands::parse(&b.command, &b.args).is_ok(),
                    "{key:?} -> {}",
                    b.command
                );
            }
        }
    }

    #[test]
    fn the_movement_characters_are_used_by_no_other_binding() {
        // `h j k l n e i`, lower case or upper case, belong to movement only.
        let map = Keymap::defaults(&KeysConfig::default());
        for c in "jkl"
            .chars()
            .chain("hjkl".chars().map(|c| c.to_ascii_uppercase()))
        {
            if let Some(b) = Keymap::get(&map.prefix, k(&c.to_string())) {
                assert!(
                    b.command.starts_with("pane.focus") || b.command.starts_with("pane.resize"),
                    "{c} -> {}",
                    b.command
                );
            }
        }
        for c in "nei".chars() {
            assert!(Keymap::get(&map.prefix, k(&c.to_string())).is_none(), "{c}");
        }
    }

    #[test]
    fn capital_letters_are_looked_up_as_lower_case_with_shift() {
        let from_text = k("V");
        let from_reader = Key {
            code: Code::Char('v'),
            mods: Mods {
                shift: true,
                ..Mods::NONE
            },
        };
        assert_eq!(normalize(from_text), from_reader);
        assert_eq!(
            normalize(Key {
                code: Code::Char('V'),
                mods: Mods::NONE
            }),
            from_reader
        );
    }

    fn copy_command(map: &Keymap, key: &str) -> Option<String> {
        Keymap::get(&map.copy, k(key)).map(|b| b.command.clone())
    }

    #[test]
    fn the_copy_table_has_the_vi_keys_by_default() {
        let map = Keymap::defaults(&KeysConfig::default());
        for (key, command) in [
            ("h", "copy.left"),
            ("j", "copy.down"),
            ("k", "copy.up"),
            ("l", "copy.right"),
            ("w", "copy.word-next"),
            ("b", "copy.word-back"),
            ("e", "copy.word-end"),
            ("0", "copy.line-start"),
            ("^", "copy.line-first-char"),
            ("$", "copy.line-end"),
            ("g", "copy.top"),
            ("G", "copy.bottom"),
            ("ctrl+u", "copy.half-page-up"),
            ("ctrl+d", "copy.half-page-down"),
            ("ctrl+b", "copy.page-up"),
            ("ctrl+f", "copy.page-down"),
            ("ctrl+v", "copy.rectangle-toggle"),
            ("pageup", "copy.page-up"),
            ("pagedown", "copy.page-down"),
            ("/", "copy.search-forward"),
            ("?", "copy.search-backward"),
            ("n", "copy.search-next"),
            ("N", "copy.search-previous"),
            ("v", "copy.select-char"),
            ("V", "copy.select-line"),
            ("y", "copy.yank"),
            ("Y", "copy.yank-stay"),
            ("o", "copy.open-link"),
            ("s", "copy.jump"),
            ("[", "copy.prompt-previous"),
            ("]", "copy.prompt-next"),
            ("O", "copy.select-output"),
            ("escape", "copy.cancel"),
            ("enter", "copy.exit"),
            ("q", "copy.exit"),
        ] {
            assert_eq!(copy_command(&map, key).as_deref(), Some(command), "{key}");
        }
        assert_eq!(
            Keymap::get(&map.prefix, k("[")).map(|b| b.command.as_str()),
            Some("copy.enter")
        );
        assert_eq!(
            Keymap::get(&map.prefix, k("]")).map(|b| b.command.as_str()),
            Some("pane.paste")
        );
    }

    #[test]
    fn the_movement_keys_win_in_the_copy_table_and_what_they_took_moves_on() {
        let config = KeysConfig {
            nav: ['h', 'n', 'e', 'i'],
            ..KeysConfig::default()
        };
        let map = Keymap::defaults(&config);
        for (key, command) in [
            ("h", "copy.left"),
            ("n", "copy.down"),
            ("e", "copy.up"),
            ("i", "copy.right"),
            ("k", "copy.search-next"),
            ("K", "copy.search-previous"),
            ("j", "copy.word-end"),
        ] {
            assert_eq!(copy_command(&map, key).as_deref(), Some(command), "{key}");
        }
        // The capital of a movement key is not a movement, and its search key moved too.
        assert_eq!(copy_command(&map, "N"), None);
        // A replacement that is a movement key as well leaves the command without a key.
        let config = KeysConfig {
            nav: ['h', 'n', 'k', 'j'],
            ..KeysConfig::default()
        };
        let map = Keymap::defaults(&config);
        assert_eq!(copy_command(&map, "n").as_deref(), Some("copy.down"));
        assert!(
            !map.copy.values().any(|b| b.command == "copy.search-next"),
            "no key is left for it"
        );
    }

    #[test]
    fn the_notes_hint_goes_first_when_other_sessions_wait_and_a_narrow_line_keeps_it() {
        let map = default_map();
        let plain = hint_line(&map.prefix, 200, false);
        let first = hint_line(&map.prefix, 200, true);
        assert!(plain.contains(" notes") && first.contains(" notes"));
        assert!(
            first
                .trim_start()
                .split("  ")
                .next()
                .unwrap()
                .ends_with(" notes")
        );
        // The width that cuts the notes item out of the plain line keeps it in the other.
        let at = plain.find(" notes").unwrap();
        let narrow = at;
        assert!(!hint_line(&map.prefix, narrow, false).contains(" notes"));
        assert!(hint_line(&map.prefix, narrow.max(30), true).contains(" notes"));
    }
}
