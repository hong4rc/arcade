//! Reading the lines a pane's program prints, for `arcade wait --output`.
//!
//! The bytes the program wrote are cut into lines as they arrive, with the escape sequences
//! taken out, so what is matched is the text a person would read. It works on the byte stream
//! and not on the screen, so a program that prints faster than the screen is drawn misses no
//! line. It is on the path of every byte of a pane that has a wait on its output, so it keeps
//! no more than one line of limited length, copies nothing it does not keep, and is not on
//! that path at all when no wait is there (the pane then has no [`Tap`]).

/// The longest line that is kept, in bytes. A line that goes on longer is cut here and what was
/// kept is matched at once; the rest of that line is thrown away, up to the next line break.
pub const MAX_LINE: usize = 16 * 1024;

/// How long a control string (OSC, DCS, APC) may be before it is taken to be no string: the
/// clipboard sequence may carry a megabyte.
const MAX_STRING: usize = 2 * 1024 * 1024;

/// How long the parameters of a CSI sequence may be before it is taken to be no sequence.
const MAX_CSI: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Text,
    /// After ESC.
    Esc,
    /// ESC and an intermediate byte: waits for the final byte.
    EscIntermediate,
    Csi,
    /// An OSC, ended by BEL or ST.
    Osc,
    /// A DCS, APC, PM or SOS, ended by ST.
    Str,
    /// ESC seen inside an OSC or a string: a backslash makes the ST.
    StringEsc(bool),
}

/// Cuts a stream of bytes into lines without escape sequences.
#[derive(Debug)]
pub struct Splitter {
    line: Vec<u8>,
    state: State,
    /// How many bytes the sequence in progress has had.
    length: usize,
    /// A carriage return came and is not yet known to be the start of CR LF.
    cr: bool,
    /// The line was cut at `MAX_LINE`: the rest of it is thrown away.
    skipping: bool,
    /// The text before a lone carriage return was given out as a line, and nothing has been
    /// kept since: a line feed that follows ends no line of its own.
    flushed: bool,
}

impl Default for Splitter {
    fn default() -> Self {
        Self::new()
    }
}

impl Splitter {
    pub fn new() -> Splitter {
        Splitter {
            line: Vec::new(),
            state: State::Text,
            length: 0,
            cr: false,
            skipping: false,
            flushed: false,
        }
    }

    /// Some of a line has been kept and the line is not complete.
    pub fn mid_line(&self) -> bool {
        !self.line.is_empty()
    }

    /// Give bytes; `line` is called with each line that is complete: at a line feed, at a
    /// carriage return that is not followed by a line feed (a program that draws a progress
    /// figure over itself prints each figure as a line), and when a line reaches `MAX_LINE`.
    pub fn feed(&mut self, bytes: &[u8], mut line: impl FnMut(&[u8])) {
        let mut at = 0;
        while at < bytes.len() {
            if self.state != State::Text {
                at += self.skip_sequence(&bytes[at..]);
                continue;
            }
            // A carriage return waits for the next byte to say what it was.
            if self.cr {
                self.cr = false;
                if bytes[at] == b'\n' {
                    at += 1;
                    self.end_line(&mut line, true);
                    continue;
                }
                self.end_line(&mut line, false);
            }
            let start = at;
            while at < bytes.len() && bytes[at] >= 0x20 && bytes[at] != 0x7f {
                at += 1;
            }
            if at > start {
                self.keep(&bytes[start..at], &mut line);
            }
            let Some(&byte) = bytes.get(at) else {
                break;
            };
            at += 1;
            match byte {
                0x1b => {
                    self.state = State::Esc;
                    self.length = 0;
                }
                b'\n' => self.end_line(&mut line, true),
                b'\r' => self.cr = true,
                b'\t' => self.keep(b"\t", &mut line),
                // Other control characters (a bell, a backspace) are no text.
                _ => {}
            }
        }
    }

    /// Add text to the line; a line that reaches the limit is given out and the rest of it is
    /// dropped.
    fn keep(&mut self, text: &[u8], line: &mut impl FnMut(&[u8])) {
        if self.skipping {
            return;
        }
        self.flushed = false;
        let room = MAX_LINE - self.line.len();
        if text.len() < room {
            self.line.extend_from_slice(text);
            return;
        }
        self.line.extend_from_slice(&text[..room]);
        line(&self.line);
        self.line.clear();
        self.skipping = true;
    }

    /// A line feed (`real`) or a carriage return that no line feed followed. An empty line is
    /// given only for a real line feed: a lone carriage return after another is no line.
    fn end_line(&mut self, line: &mut impl FnMut(&[u8]), real: bool) {
        let cut = self.skipping;
        self.skipping = false;
        let wanted = if real {
            !(self.line.is_empty() && self.flushed)
        } else {
            !self.line.is_empty()
        };
        if !cut && wanted {
            line(&self.line);
        }
        self.flushed = !real && !cut && wanted;
        self.line.clear();
    }

    /// Read the part of an escape sequence at the start of `bytes`; returns how many bytes it
    /// took. Leaves the state at `Text` when the sequence ends.
    fn skip_sequence(&mut self, bytes: &[u8]) -> usize {
        for (i, &byte) in bytes.iter().enumerate() {
            self.length += 1;
            match self.state {
                State::Text => return i,
                State::Esc => match byte {
                    b'[' => {
                        self.state = State::Csi;
                        self.length = 0;
                    }
                    b']' => {
                        self.state = State::Osc;
                        self.length = 0;
                    }
                    b'P' | b'_' | b'^' | b'X' => {
                        self.state = State::Str;
                        self.length = 0;
                    }
                    0x20..=0x2f => self.state = State::EscIntermediate,
                    // ESC ESC: the second one starts again.
                    0x1b => {}
                    // The sequence is this one byte (`ESC c`, `ESC 7`).
                    _ => self.state = State::Text,
                },
                State::EscIntermediate => {
                    if (0x30..=0x7e).contains(&byte) || self.length > MAX_CSI {
                        self.state = State::Text;
                    }
                }
                State::Csi => match byte {
                    0x40..=0x7e => self.state = State::Text,
                    0x1b => {
                        self.state = State::Esc;
                        self.length = 0;
                    }
                    // A cancel, or too long to be one: the bytes were text after all.
                    0x18 | 0x1a => self.state = State::Text,
                    _ if self.length > MAX_CSI => self.state = State::Text,
                    _ => {}
                },
                State::Osc => match byte {
                    0x07 => self.state = State::Text,
                    0x1b => self.state = State::StringEsc(true),
                    0x18 | 0x1a => self.state = State::Text,
                    _ if self.length > MAX_STRING => self.state = State::Text,
                    _ => {}
                },
                State::Str => match byte {
                    0x1b => self.state = State::StringEsc(false),
                    0x18 | 0x1a => self.state = State::Text,
                    _ if self.length > MAX_STRING => self.state = State::Text,
                    _ => {}
                },
                State::StringEsc(_) => {
                    if byte == b'\\' {
                        self.state = State::Text;
                    } else {
                        // Not the end of the string: this byte starts a new sequence.
                        self.state = State::Esc;
                        self.length = 0;
                        return i;
                    }
                }
            }
            if self.state == State::Text {
                return i + 1;
            }
        }
        bytes.len()
    }
}

/// What a pane with a wait on its output holds: the splitter, and the patterns to match each
/// line against, one for each wait.
pub struct Tap {
    splitter: Splitter,
    matchers: Vec<Matcher>,
    hits: Vec<(u64, Vec<u8>)>,
}

struct Matcher {
    wait: u64,
    regex: regex::bytes::Regex,
    /// The wait began in the middle of a line: that line is not new, and is not matched.
    skip_first: bool,
}

impl Default for Tap {
    fn default() -> Self {
        Self::new()
    }
}

impl Tap {
    pub fn new() -> Tap {
        Tap {
            splitter: Splitter::new(),
            matchers: Vec::new(),
            hits: Vec::new(),
        }
    }

    /// Match every line from now on against `regex`, for the wait `id`.
    pub fn add(&mut self, id: u64, regex: regex::bytes::Regex) {
        self.matchers.push(Matcher {
            wait: id,
            regex,
            skip_first: self.splitter.mid_line(),
        });
    }

    /// Stop matching for the wait `id`. True when no wait is left.
    pub fn remove(&mut self, id: u64) -> bool {
        self.matchers.retain(|m| m.wait != id);
        self.hits.retain(|(wait, _)| *wait != id);
        self.matchers.is_empty()
    }

    /// The bytes a program wrote.
    pub fn feed(&mut self, bytes: &[u8]) {
        let Tap {
            splitter,
            matchers,
            hits,
        } = self;
        splitter.feed(bytes, |line| {
            for matcher in matchers.iter_mut() {
                if std::mem::take(&mut matcher.skip_first) {
                    continue;
                }
                if matcher.regex.is_match(line) {
                    hits.push((matcher.wait, line.to_vec()));
                }
            }
        });
    }

    /// The lines that matched since the last call, each with the wait it is for.
    pub fn take_hits(&mut self) -> Vec<(u64, Vec<u8>)> {
        std::mem::take(&mut self.hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(chunks: &[&[u8]]) -> Vec<String> {
        let mut splitter = Splitter::new();
        let mut out = Vec::new();
        for chunk in chunks {
            splitter.feed(chunk, |l| out.push(String::from_utf8_lossy(l).into_owned()));
        }
        out
    }

    #[test]
    fn text_is_cut_at_line_feeds_and_the_last_unfinished_line_waits() {
        assert_eq!(lines(&[b"one\ntwo\nthr"]), ["one", "two"]);
        assert_eq!(lines(&[b"one\ntwo\nthr", b"ee\n"]), ["one", "two", "three"]);
        assert_eq!(lines(&[b"a\n\nb\n"]), ["a", "", "b"]);
    }

    #[test]
    fn a_carriage_return_and_line_feed_is_one_break_and_a_lone_return_starts_over() {
        assert_eq!(lines(&[b"one\r\ntwo\r\n"]), ["one", "two"]);
        assert_eq!(lines(&[b"one\r", b"\ntwo\r\n"]), ["one", "two"]);
        assert_eq!(
            lines(&[b"10%\r20%\r30%\ndone\n"]),
            ["10%", "20%", "30%", "done"]
        );
        assert_eq!(lines(&[b"a\r\r\nb\n"]), ["a", "b"]);
    }

    #[test]
    fn colours_and_other_escape_sequences_are_taken_out() {
        assert_eq!(
            lines(&[b"\x1b[1;31mred\x1b[0m and \x1b[38;5;200mpink\x1b[m\n"]),
            ["red and pink"]
        );
        assert_eq!(lines(&[b"a\x1b]0;a title\x07b\n"]), ["ab"]);
        assert_eq!(
            lines(&[b"a\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\b\n"]),
            ["alinkb"]
        );
        assert_eq!(lines(&[b"a\x1bPq data\x1b\\b\n"]), ["ab"]);
        assert_eq!(lines(&[b"a\x1b7b\x1bc\n"]), ["ab"]);
        assert_eq!(lines(&[b"a\x1b(Bb\n"]), ["ab"]);
        assert_eq!(lines(&[b"a\x07\x08b\n"]), ["ab"]);
        assert_eq!(lines(&[b"a\tb\n"]), ["a\tb"]);
    }

    #[test]
    fn a_sequence_cut_between_two_reads_is_still_taken_out() {
        assert_eq!(
            lines(&[b"a\x1b", b"[3", b"1mb\x1b]0;ti", b"tle\x07", b"c\n"]),
            ["abc"]
        );
        assert_eq!(lines(&[b"a\x1b]0;t\x1b", b"\\b\n"]), ["ab"]);
        // An escape that is not the end of a string starts another sequence.
        assert_eq!(lines(&[b"a\x1b]0;t\x1b[31mb\n"]), ["ab"]);
    }

    #[test]
    fn a_sequence_that_never_ends_does_not_swallow_the_text_for_ever() {
        let mut text = b"\x1b[".to_vec();
        text.extend_from_slice(&[b'0'; 200]);
        text.extend_from_slice(b"\nafter\n");
        let got = lines(&[&text]);
        assert_eq!(got.last().map(String::as_str), Some("after"), "{got:?}");
    }

    #[test]
    fn characters_made_of_several_bytes_come_through_whole() {
        assert_eq!(
            lines(&[b"Vi\xe1\xbb\x87t Nam \xe6\x97\xa5 \xf0\x9f\x91\x8d\n"]),
            ["Việt Nam 日 👍"]
        );
        assert_eq!(lines(&[b"\xe6\x97", b"\xa5\n"]), ["日"]);
    }

    #[test]
    fn a_line_that_never_ends_is_cut_and_matched_once_and_holds_no_more_memory() {
        let mut splitter = Splitter::new();
        let mut got = Vec::new();
        let chunk = vec![b'x'; 64 * 1024];
        // 256 MB without a line break.
        for _ in 0..4096 {
            splitter.feed(&chunk, |l| got.push(l.len()));
            assert!(
                splitter.line.capacity() <= 2 * MAX_LINE,
                "{}",
                splitter.line.capacity()
            );
        }
        assert_eq!(got, [MAX_LINE]);
        // The line break ends the dropped rest, and the next line is a line again.
        splitter.feed(b"\nnext\n", |l| got.push(l.len()));
        assert_eq!(got, [MAX_LINE, 4]);
    }

    #[test]
    fn a_cut_line_matches_on_the_part_that_was_kept() {
        let mut tap = Tap::new();
        tap.add(1, regex::bytes::Regex::new("^x+$").unwrap());
        tap.add(2, regex::bytes::Regex::new("never").unwrap());
        tap.feed(&vec![b'x'; MAX_LINE * 3]);
        let hits = tap.take_hits();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].0, hits[0].1.len()), (1, MAX_LINE));
    }

    #[test]
    fn a_wait_that_begins_in_the_middle_of_a_line_does_not_match_that_line() {
        let mut tap = Tap::new();
        tap.add(1, regex::bytes::Regex::new("a").unwrap());
        tap.feed(b"half a li");
        tap.add(2, regex::bytes::Regex::new("a").unwrap());
        tap.feed(b"ne\nanother\n");
        let hits: Vec<(u64, String)> = tap
            .take_hits()
            .into_iter()
            .map(|(id, l)| (id, String::from_utf8(l).unwrap()))
            .collect();
        assert_eq!(
            hits,
            [
                (1, "half a line".to_string()),
                (1, "another".to_string()),
                (2, "another".to_string())
            ]
        );
    }

    #[test]
    fn the_tap_keeps_a_hit_for_each_wait_it_matches_and_forgets_a_wait_that_ends() {
        let mut tap = Tap::new();
        tap.add(1, regex::bytes::Regex::new("err(or)?").unwrap());
        tap.add(2, regex::bytes::Regex::new("^ok$").unwrap());
        tap.feed(b"fine\nerror here\nok\n\x1b[31merr\x1b[0m\n");
        let hits: Vec<(u64, String)> = tap
            .take_hits()
            .into_iter()
            .map(|(id, l)| (id, String::from_utf8(l).unwrap()))
            .collect();
        assert_eq!(
            hits,
            [
                (1, "error here".to_string()),
                (2, "ok".to_string()),
                (1, "err".to_string())
            ]
        );
        assert!(tap.take_hits().is_empty());
        assert!(!tap.remove(1));
        tap.feed(b"error\nok\n");
        assert_eq!(tap.take_hits().len(), 1);
        assert!(tap.remove(2));
    }
}
