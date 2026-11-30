//! The buffer Arcade keeps for itself, and how a copy reaches the system clipboard.
//!
//! A copy is kept in the buffer and then goes out in exactly one way, chosen by the settings:
//! as an OSC 52 sequence for the client that copied, as the input of a command, or not at all.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::config::{ClipboardConfig, ClipboardMode};

/// Above this many bytes after encoding, a terminal may quietly drop an OSC 52 sequence.
pub const OSC52_WARN_BYTES: usize = 100 * 1024;

/// How many buffers are kept, as in tmux (`buffer-limit`): when a copy makes one more, the oldest
/// buffer that has a name of its own giving no more is let go first.
pub const MAX_BUFFERS: usize = 50;

/// The most one buffer may hold. A copy of more still goes out to the clipboard the way the
/// settings say, but is not kept as a buffer.
pub const MAX_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// The longest name a buffer may have.
pub const MAX_NAME: usize = 128;

/// One buffer: a name (`buffer0000` and so on for a copy, or one that was given) and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buffer {
    pub name: String,
    pub text: String,
    /// The name was made for it, not given.
    pub automatic: bool,
}

/// The buffers Arcade keeps for itself, the newest first. What the last copy held is the first;
/// it is what `pane.paste` writes.
#[derive(Default)]
pub struct Clipboard {
    buffers: Vec<Buffer>,
    /// The number the next automatic name has.
    next: u64,
}

/// What a copy did, for the line on the status bar.
pub struct Sent {
    /// Bytes for the client's terminal (an OSC 52 sequence), when that is the way.
    pub osc52: Option<Vec<u8>>,
    pub message: String,
}

/// The first characters of a text on one line, for a list: line breaks and other control
/// characters are written as backslash sequences, and `...` ends a text that was cut.
pub fn sample(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for (count, c) in text.chars().enumerate() {
        if count == limit {
            out.push_str("...");
            return out;
        }
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

impl Clipboard {
    /// What the last copy held.
    pub fn buffer(&self) -> Option<&str> {
        self.buffers.first().map(|b| b.text.as_str())
    }

    /// Every buffer, the newest first.
    pub fn all(&self) -> &[Buffer] {
        &self.buffers
    }

    /// Put back what the last copy held (a snapshot of a program that kept only that).
    pub fn restore(&mut self, text: Option<String>) {
        self.buffers.clear();
        if let Some(text) = text {
            let _ = self.add(text, None);
        }
    }

    /// Put back every buffer, as `all` gave them.
    pub fn restore_all(&mut self, buffers: Vec<Buffer>) {
        self.next = buffers
            .iter()
            .filter(|b| b.automatic)
            .filter_map(|b| b.name.strip_prefix("buffer")?.parse::<u64>().ok())
            .max()
            .map_or(0, |n| n + 1);
        self.buffers = buffers;
    }

    /// The buffer called `name`, or the newest.
    pub fn get(&self, name: Option<&str>) -> Result<&Buffer, String> {
        match name {
            None => self
                .buffers
                .first()
                .ok_or_else(|| "no buffer: nothing has been copied yet".to_string()),
            Some(name) => self
                .buffers
                .iter()
                .find(|b| b.name == name)
                .ok_or_else(|| format!("no buffer called {name}")),
        }
    }

    /// Make a buffer the newest, with an automatic name or the one given (a buffer of that name
    /// is replaced). Too much text is refused, and so is a new name when every buffer is named
    /// and the limit is reached. The name comes back.
    pub fn add(&mut self, text: String, name: Option<&str>) -> Result<String, String> {
        if text.len() > MAX_BUFFER_BYTES {
            return Err(format!(
                "more than {} MiB does not fit a buffer",
                MAX_BUFFER_BYTES / (1024 * 1024)
            ));
        }
        let buffer = match name {
            Some(name) => {
                if name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control) {
                    return Err(format!(
                        "a buffer name is 1 to {MAX_NAME} characters with no control character"
                    ));
                }
                self.buffers.retain(|b| b.name != name);
                Buffer {
                    name: name.to_string(),
                    text,
                    automatic: false,
                }
            }
            None => {
                let made = format!("buffer{:04}", self.next);
                self.next += 1;
                Buffer {
                    name: made,
                    text,
                    automatic: true,
                }
            }
        };
        if self.buffers.len() >= MAX_BUFFERS {
            match self.buffers.iter().rposition(|b| b.automatic) {
                Some(oldest) => {
                    self.buffers.remove(oldest);
                }
                None => {
                    return Err(format!(
                        "{MAX_BUFFERS} buffers have names: delete one first"
                    ));
                }
            }
        }
        let name = buffer.name.clone();
        self.buffers.insert(0, buffer);
        Ok(name)
    }

    /// Take a buffer away: the one called `name`, or the newest. Its name comes back.
    pub fn delete(&mut self, name: Option<&str>) -> Result<String, String> {
        let at = match name {
            None => (!self.buffers.is_empty())
                .then_some(0)
                .ok_or_else(|| "no buffer: nothing has been copied yet".to_string())?,
            Some(name) => self
                .buffers
                .iter()
                .position(|b| b.name == name)
                .ok_or_else(|| format!("no buffer called {name}"))?,
        };
        Ok(self.buffers.remove(at).name)
    }

    /// Keep `text` as the newest buffer and send it the way the settings say.
    pub fn copy(&mut self, text: &str, config: &ClipboardConfig) -> Sent {
        let kept = self.add(text.to_string(), None);
        let mut sent = self.send(text, config);
        if kept.is_err() {
            sent.message.push_str("; too large to keep as a buffer");
        }
        sent
    }

    /// Send `text` the way the settings say, without keeping it as a buffer.
    pub fn send(&self, text: &str, config: &ClipboardConfig) -> Sent {
        let chars = text.chars().count();
        match config.mode {
            ClipboardMode::Osc52 => {
                let encoded = base64(text.as_bytes());
                let mut message = format!("copied {chars} characters");
                if encoded.len() > OSC52_WARN_BYTES {
                    message.push_str("; the terminal may have ignored so much");
                }
                let mut bytes = b"\x1b]52;c;".to_vec();
                bytes.extend_from_slice(encoded.as_bytes());
                bytes.push(0x07);
                Sent {
                    osc52: Some(bytes),
                    message,
                }
            }
            ClipboardMode::Command => {
                let message = match config.command.as_deref() {
                    Some(command) => match pipe_to(command, text) {
                        Ok(()) => format!("copied {chars} characters"),
                        Err(e) => format!("could not run the clipboard command: {e}"),
                    },
                    None => "no clipboard command is set".to_string(),
                };
                Sent {
                    osc52: None,
                    message,
                }
            }
            ClipboardMode::Off => Sent {
                osc52: None,
                message: format!("kept {chars} characters in the buffer"),
            },
        }
    }
}

/// Run `command` with `text` as its input. The call returns at once: a helper thread feeds
/// the command and waits for it, so a slow command never holds up the daemon.
fn pipe_to(command: &str, text: &str) -> std::io::Result<()> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take();
    let text = text.to_string();
    std::thread::spawn(move || {
        if let Some(stdin) = stdin.as_mut() {
            let _ = stdin.write_all(text.as_bytes());
        }
        drop(stdin);
        let _ = child.wait();
    });
    Ok(())
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(char::from(ALPHABET[(n >> 18) as usize & 63]));
        out.push(char::from(ALPHABET[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(ALPHABET[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(ALPHABET[n as usize & 63])
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(mode: ClipboardMode) -> ClipboardConfig {
        ClipboardConfig {
            mode,
            command: None,
            allow_pane_write: true,
        }
    }

    #[test]
    fn base64_matches_the_known_answers() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64("Việt".as_bytes()), "Vmnhu4d0");
    }

    #[test]
    fn osc52_mode_gives_the_sequence_and_keeps_the_buffer() {
        let mut clipboard = Clipboard::default();
        let sent = clipboard.copy("hi", &config(ClipboardMode::Osc52));
        assert_eq!(sent.osc52.unwrap(), b"\x1b]52;c;aGk=\x07");
        assert_eq!(sent.message, "copied 2 characters");
        assert_eq!(clipboard.buffer(), Some("hi"));
    }

    #[test]
    fn a_very_large_copy_comes_with_a_warning() {
        let mut clipboard = Clipboard::default();
        let sent = clipboard.copy(&"x".repeat(100_000), &config(ClipboardMode::Osc52));
        assert!(
            sent.message.contains("may have ignored"),
            "{}",
            sent.message
        );
        let sent = clipboard.copy("small", &config(ClipboardMode::Osc52));
        assert!(!sent.message.contains("ignored"));
    }

    #[test]
    fn off_mode_only_keeps_the_buffer() {
        let mut clipboard = Clipboard::default();
        let sent = clipboard.copy("abc", &config(ClipboardMode::Off));
        assert!(sent.osc52.is_none());
        assert_eq!(clipboard.buffer(), Some("abc"));
        assert!(sent.message.contains("kept 3"));
    }

    #[test]
    fn every_copy_is_a_buffer_with_a_name_the_newest_first_and_at_most_fifty_are_kept() {
        let mut clipboard = Clipboard::default();
        for n in 0..60 {
            clipboard.copy(&format!("text {n}"), &config(ClipboardMode::Off));
        }
        assert_eq!(clipboard.all().len(), MAX_BUFFERS);
        assert_eq!(clipboard.all()[0].name, "buffer0059");
        assert_eq!(clipboard.buffer(), Some("text 59"));
        assert_eq!(clipboard.all()[MAX_BUFFERS - 1].name, "buffer0010");
        assert_eq!(clipboard.get(Some("buffer0010")).unwrap().text, "text 10");
        assert!(clipboard.get(Some("buffer0009")).is_err());
    }

    #[test]
    fn a_named_buffer_is_replaced_by_the_same_name_and_survives_the_limit() {
        let mut clipboard = Clipboard::default();
        clipboard.add("keep".into(), Some("mine")).unwrap();
        for n in 0..70 {
            clipboard.copy(&format!("t{n}"), &config(ClipboardMode::Off));
        }
        assert_eq!(clipboard.all().len(), MAX_BUFFERS);
        assert_eq!(clipboard.get(Some("mine")).unwrap().text, "keep");
        clipboard.add("again".into(), Some("mine")).unwrap();
        assert_eq!(clipboard.all()[0].name, "mine");
        assert_eq!(
            clipboard.all().iter().filter(|b| b.name == "mine").count(),
            1
        );
        assert_eq!(clipboard.buffer(), Some("again"));
    }

    #[test]
    fn fifty_named_buffers_refuse_a_fifty_first_and_a_copy_goes_out_all_the_same() {
        let mut clipboard = Clipboard::default();
        for n in 0..MAX_BUFFERS {
            clipboard.add("x".into(), Some(&format!("n{n}"))).unwrap();
        }
        assert!(clipboard.add("y".into(), Some("one-more")).is_err());
        // A copy that cannot be kept still goes to the clipboard, and says so.
        let sent = clipboard.copy("z", &config(ClipboardMode::Osc52));
        assert!(sent.osc52.is_some());
        assert!(sent.message.contains("keep"), "{}", sent.message);
        assert_eq!(clipboard.buffer(), Some("x"));
    }

    #[test]
    fn a_buffer_has_a_size_limit_a_name_limit_and_no_control_characters_in_its_name() {
        let mut clipboard = Clipboard::default();
        assert!(
            clipboard
                .add("x".repeat(MAX_BUFFER_BYTES + 1), None)
                .is_err()
        );
        assert!(clipboard.add("x".repeat(MAX_BUFFER_BYTES), None).is_ok());
        for bad in ["", "a\nb", &"n".repeat(MAX_NAME + 1)] {
            assert!(clipboard.add("t".into(), Some(bad)).is_err(), "{bad:?}");
        }
        assert!(clipboard.add("t".into(), Some("tên")).is_ok());
    }

    #[test]
    fn deleting_takes_the_newest_or_the_one_named_and_says_when_there_is_none() {
        let mut clipboard = Clipboard::default();
        assert!(clipboard.delete(None).is_err());
        clipboard.add("a".into(), Some("one")).unwrap();
        clipboard.add("b".into(), Some("two")).unwrap();
        assert_eq!(clipboard.delete(Some("one")).unwrap(), "one");
        assert!(clipboard.delete(Some("one")).is_err());
        assert_eq!(clipboard.delete(None).unwrap(), "two");
        assert!(clipboard.all().is_empty());
        // Names go on from where they were.
        clipboard.copy("c", &config(ClipboardMode::Off));
        assert_eq!(clipboard.all()[0].name, "buffer0000");
    }

    #[test]
    fn restored_buffers_go_on_from_the_highest_automatic_name() {
        let mut clipboard = Clipboard::default();
        clipboard.restore_all(vec![
            Buffer {
                name: "buffer0007".into(),
                text: "b".into(),
                automatic: true,
            },
            Buffer {
                name: "buffer0003".into(),
                text: "a".into(),
                automatic: true,
            },
        ]);
        clipboard.copy("c", &config(ClipboardMode::Off));
        assert_eq!(clipboard.all()[0].name, "buffer0008");
        clipboard.restore(Some("old".into()));
        assert_eq!(clipboard.all().len(), 1);
        assert_eq!(clipboard.buffer(), Some("old"));
    }

    #[test]
    fn a_sample_is_on_one_line_cut_and_shows_what_it_cannot_print() {
        assert_eq!(sample("a\nb\tc\\", 50), "a\\nb\\tc\\\\");
        assert_eq!(sample("\u{1b}[0m", 50), "\\x1b[0m");
        assert_eq!(sample("abcdef", 3), "abc...");
        assert_eq!(sample("abc", 3), "abc");
        assert_eq!(sample("Việt Nam", 4), "Việt...");
        assert_eq!(sample("", 3), "");
    }

    #[test]
    fn command_mode_feeds_the_command_once_and_sends_no_sequence() {
        let dir = std::env::temp_dir().join(format!("arcade-clip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("out");
        let mut settings = config(ClipboardMode::Command);
        settings.command = Some(format!("cat >> '{}'", file.display()));
        let mut clipboard = Clipboard::default();
        let sent = clipboard.copy("once", &settings);
        assert!(sent.osc52.is_none());
        assert_eq!(sent.message, "copied 4 characters");
        for _ in 0..100 {
            if std::fs::read_to_string(&file).is_ok_and(|t| t == "once") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "once");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
