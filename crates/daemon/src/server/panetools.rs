//! The commands that act on one pane from outside it, for scripts: find a pane (`pane.list`),
//! read its screen (`pane.capture`), and the way a pane is named by `-t` (`resolve_target`).
//! Sending keys is `sendkeys.rs`, waiting is `waits.rs`.

use super::notices::fields;
use super::*;
use crate::screentext::{self, Options};
use crate::sendkeys::{self, Mode, Request};

/// What `arcade send-keys` or a paste sent that waits for the pane's program to read what is
/// ahead of it: the connection to answer (a paste from the keyboard has none), the bytes, and how
/// many of them have gone into the pane's input.
pub(super) struct PendingSend {
    pub client: Option<u64>,
    data: Vec<u8>,
    sent: usize,
}

/// How many sends may wait for one pane.
const MAX_PENDING_SENDS: usize = 64;

/// The most that goes into a pane's input in one step of a send that waits.
pub(super) const SEND_STEP: usize = 64 * 1024;

/// A text for one field of a tab separated line: no control character that would break the line.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Server {
    /// The windows a target names: `<session>:<window>`, or just `<window>` for those of every
    /// session. A window is its number, or its name. Several windows can match; none is an error.
    pub(super) fn find_windows(&self, text: &str) -> Result<Vec<(u64, u64)>, String> {
        let in_session = |session: &Session, window: &str| -> Vec<u64> {
            if let Ok(number) = window.parse::<usize>() {
                let by_number: Vec<u64> = session
                    .windows
                    .iter()
                    .filter(|w| w.number == number)
                    .map(|w| w.id)
                    .collect();
                if !by_number.is_empty() {
                    return by_number;
                }
            }
            session
                .windows
                .iter()
                .filter(|w| w.name == window)
                .map(|w| w.id)
                .collect()
        };
        // The session is the part before a colon that names one; names may hold colons.
        for (at, _) in text.match_indices(':') {
            let (name, window) = (&text[..at], &text[at + 1..]);
            let owners: Vec<&Session> = self.sessions.values().filter(|s| s.name == name).collect();
            let [session] = owners[..] else {
                if owners.len() > 1 {
                    return Err(format!("several sessions are called {name:?}"));
                }
                continue;
            };
            if window.is_empty() {
                return Ok(vec![(session.id, session.current)]);
            }
            let found = in_session(session, window);
            if found.is_empty() {
                return Err(format!("no window {window:?} in session {name:?}"));
            }
            return Ok(found.into_iter().map(|w| (session.id, w)).collect());
        }
        let found: Vec<(u64, u64)> = self
            .sessions
            .values()
            .flat_map(|s| in_session(s, text).into_iter().map(|w| (s.id, w)))
            .collect();
        if found.is_empty() {
            Err(format!("no window {text:?}"))
        } else {
            Ok(found)
        }
    }

    /// The pane a `-t` names: a pane number (`147` or `%147`), `<session>:<window>` for the pane
    /// in focus of that window, or `<session>:<window>.<position>` for the pane at that position
    /// (counted from 0, as `list-panes` says). Not a guess: a name that is nothing, or several
    /// things, is an error.
    pub(super) fn resolve_target(&self, text: &str) -> Result<u64, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("the pane to act on is empty".to_string());
        }
        let digits = text.strip_prefix('%').unwrap_or(text);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return digits
                .parse::<u64>()
                .ok()
                .filter(|id| self.locate_pane(*id).is_some())
                .ok_or_else(|| format!("no such pane: {text}"));
        }
        if !text.contains(':') {
            return Err(format!(
                "no such pane: {text} (use a pane number, or <session>:<window>[.<position>])"
            ));
        }
        // The window as a whole first: a window may be called `a.b`.
        let (windows, position) = match self.find_windows(text) {
            Ok(windows) => (windows, None),
            Err(whole) => match text.rsplit_once('.') {
                Some((window, position)) if position.bytes().all(|b| b.is_ascii_digit()) => {
                    let position: usize = position
                        .parse()
                        .map_err(|_| format!("not a pane position: {position}"))?;
                    (self.find_windows(window)?, Some(position))
                }
                _ => return Err(whole),
            },
        };
        let [(session_id, window_id)] = windows[..] else {
            return Err(format!(
                "{text:?} names {} windows: give the session, and a number or a name that is only one",
                windows.len()
            ));
        };
        let window = self
            .sessions
            .get(&session_id)
            .and_then(|s| s.window(window_id))
            .ok_or_else(|| format!("no such window: {text}"))?;
        match position {
            None => Ok(window.focus),
            Some(position) => window
                .layout
                .rects()
                .get(position)
                .map(|(pane, _)| *pane)
                .ok_or_else(|| {
                    format!(
                        "no pane at position {position}: the window has {} panes",
                        window.layout.len()
                    )
                }),
        }
    }

    /// `arcade list-panes`: one line per pane, with tab separated fields: pane number, session,
    /// window number, window name, position in the window, column, row, columns, rows, title,
    /// the program in the foreground, whether the pane is in focus in its window (1 or 0), and
    /// whether its window is the one the session shows (1 or 0), whether its program ended and
    /// the pane stayed (empty when it runs, else the code it ended with, or `?`), and whether the
    /// pane is a popup (1 or 0). The fields `session=` and
    /// `window=` (a `-t` of a window) narrow it down.
    pub(super) fn pane_list(&self, args: &[String]) -> Result<String, String> {
        let f = fields(args);
        let only_windows = match f.get("window") {
            Some(text) => Some(self.find_windows(text)?),
            None => None,
        };
        let mut sessions: Vec<&Session> = self.sessions.values().collect();
        sessions.sort_by_key(|s| s.id);
        let mut out = String::new();
        for session in sessions {
            if f.get("session").is_some_and(|name| *name != session.name) {
                continue;
            }
            for window in &session.windows {
                if only_windows
                    .as_ref()
                    .is_some_and(|w| !w.contains(&(session.id, window.id)))
                {
                    continue;
                }
                let mut entries: Vec<(PaneId, Rect, bool)> = window
                    .layout
                    .rects()
                    .into_iter()
                    .map(|(pane, rect)| (pane, rect, false))
                    .collect();
                // A popup is listed after the panes of the layout, at its place in the window.
                if let Some(popup) = &window.popup {
                    entries.push((popup.pane, popup.inner(window.layout.area()), true));
                }
                for (position, (pane_id, rect, is_popup)) in entries.into_iter().enumerate() {
                    let Some(pane) = self.panes.get(&pane_id) else {
                        continue;
                    };
                    let program = pty::foreground_program(pane.master.as_raw_fd(), pane.pid)
                        .unwrap_or_default();
                    let dead = match (pane.dead, pane.exit_code) {
                        (false, _) => String::new(),
                        (true, Some(code)) => code.to_string(),
                        (true, None) => "?".to_string(),
                    };
                    out.push_str(&format!(
                        "{pane_id}\t{}\t{}\t{}\t{position}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{dead}\t{}\n",
                        plain(&session.name),
                        window.number,
                        plain(&window.name),
                        rect.x,
                        rect.y,
                        pane.term.cols(),
                        pane.term.rows(),
                        plain(pane.title.as_deref().unwrap_or("")),
                        plain(&program),
                        u8::from(window.focus == pane_id && !is_popup),
                        u8::from(session.current == window.id),
                        u8::from(is_popup),
                    ));
                }
            }
        }
        Ok(out)
    }

    /// `arcade capture-pane`: the text of a pane. The fields are `target`, `start` and `end`
    /// (the `-S` and `-E` values) and `flags`, a word made of `J` (join wrapped lines), `N` (keep
    /// trailing spaces), `e` (escape sequences for the style) and `a` (the screen behind the
    /// alternate screen).
    pub(super) fn pane_capture(&mut self, args: &[String]) -> Result<String, String> {
        let f = fields(args);
        let target = f.get("target").ok_or("no target pane given")?;
        let pane_id = self.resolve_target(target)?;
        let flags = f.get("flags").copied().unwrap_or("");
        let mut options = Options {
            join: flags.contains('J'),
            keep_trailing: flags.contains('N'),
            styled: flags.contains('e'),
            ..Options::default()
        };
        if let Some(start) = f.get("start") {
            options.start = screentext::parse_edge(start)?;
        }
        if let Some(end) = f.get("end") {
            options.end = screentext::parse_edge(end)?;
        }
        // What the program has written and is waiting in the terminal is read first, so that
        // what comes back is not older than what the daemon could know.
        for _ in 0..8 {
            self.read_pane(pane_id, PANE_READ_LIMIT);
            if self.panes.get(&pane_id).is_none_or(|p| !p.read_pending) {
                break;
            }
        }
        let pane = self.panes.get_mut(&pane_id).ok_or("no such pane")?;
        if flags.contains('a') {
            let text = pane
                .term
                .behind_alternate_screen(|term| screentext::capture(term, &options));
            pane.dirty = text.is_ok();
            return text.map_err(|why| match why {
                arcade_term::BehindError::NotAlternate => {
                    "the pane is not on the alternate screen: -a has no other screen to read"
                        .to_string()
                }
                arcade_term::BehindError::MidSequence => {
                    "the program is in the middle of an escape sequence: try again in a moment"
                        .to_string()
                }
            });
        }
        Ok(screentext::capture(&pane.term, &options))
    }

    /// `arcade send-keys`: the fields are `target`, `mode` (`keys`, `literal`, `hex` or `paste`)
    /// and `count`; the words to send come after a `--`. Everything is read and checked before
    /// anything is sent, so a command with a mistake sends nothing. The keys are encoded for the
    /// form the pane's program asked for, as a key typed at the keyboard is, and they count as
    /// typing (a notification that waits for the person is taken away). Returns the answer, or
    /// `None` when it comes later: a send too large to go in at once waits for the program to
    /// read, and is answered when the last of it is in the pane.
    pub(super) fn pane_send_keys(
        &mut self,
        client: u64,
        args: &[String],
    ) -> Option<(bool, String)> {
        let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
        let f = fields(&args[..split]);
        let words = args.get(split + 1..).unwrap_or(&[]);
        let prepared = (|| {
            let mode = f.get("mode").map_or(Some(Mode::Keys), |m| Mode::parse(m));
            let mode = mode.ok_or("unknown way of sending")?;
            let count = match f.get("count") {
                Some(n) => n
                    .parse::<usize>()
                    .map_err(|_| "the number of times is not a number")?,
                None => 1,
            };
            let request = Request::parse(mode, count, words)?;
            let target = f.get("target").ok_or("no target pane given")?;
            let pane_id = self.resolve_target(target)?;
            let pane = self.panes.get(&pane_id).ok_or("no such pane")?;
            if pane.dead {
                return Err(format!(
                    "pane {pane_id} is dead: its program ended (use respawn-pane to start it again)"
                ));
            }
            let modes = pane.term.key_modes();
            let bracketed = pane.term.mode(arcade_term::Mode::BracketedPaste) == Some(true);
            let bytes = request.bytes(modes, bracketed)?;
            Ok::<_, String>((pane_id, request, modes, bytes))
        })();
        let (pane_id, request, modes, bytes) = match prepared {
            Ok(p) => p,
            Err(why) => return Some((false, why)),
        };
        if self
            .panes
            .get(&pane_id)
            .is_some_and(|p| p.sends.len() >= MAX_PENDING_SENDS)
        {
            return Some((
                false,
                format!(
                    "{MAX_PENDING_SENDS} sends are already waiting for this pane to read what is ahead of them"
                ),
            ));
        }
        self.typed_into(pane_id);
        for key in request.keys() {
            let written = sendkeys::key_bytes(key, modes);
            self.note_stray(pane_id, Some(key), &written, &written, modes.kitty_flags);
        }
        match self.write_paced(pane_id, Some(client), bytes) {
            Ok(true) => Some((true, String::new())),
            Ok(false) => None,
            Err(why) => Some((false, why)),
        }
    }

    /// Give bytes to a pane's program at the pace it reads. What fits goes in as one piece, so
    /// that another command's bytes are never between its own; what does not waits its turn, in
    /// order, and goes in by steps as the program reads. Returns whether it all went in at once;
    /// if not, `client` is answered when the last of it is in (nobody is, for `None`).
    pub(super) fn write_paced(
        &mut self,
        pane_id: u64,
        client: Option<u64>,
        bytes: Vec<u8>,
    ) -> Result<bool, String> {
        let pane = self.panes.get_mut(&pane_id).ok_or("no such pane")?;
        if pane.sends.is_empty() && pane.input.len() + bytes.len() <= PANE_INPUT_SOFT_LIMIT {
            queue_pane_input(pane, &bytes);
            return Ok(true);
        }
        if pane.sends.len() >= MAX_PENDING_SENDS {
            return Err(format!(
                "{MAX_PENDING_SENDS} sends are already waiting for this pane to read what is ahead of them"
            ));
        }
        pane.sends.push_back(PendingSend {
            client,
            data: bytes,
            sent: 0,
        });
        self.pump_sends(pane_id);
        Ok(false)
    }

    /// Move what sends are waiting into the pane's input while that input has room, and answer
    /// the commands whose last byte went in.
    pub(super) fn pump_sends(&mut self, pane_id: u64) {
        let mut finished = Vec::new();
        if let Some(pane) = self.panes.get_mut(&pane_id) {
            while pane.input.len() < PANE_INPUT_SOFT_LIMIT {
                let Some(front) = pane.sends.front_mut() else {
                    break;
                };
                let end = (front.sent + SEND_STEP).min(front.data.len());
                let step = front.data[front.sent..end].to_vec();
                front.sent = end;
                let done = front.sent >= front.data.len();
                let client = front.client;
                if done {
                    pane.sends.pop_front();
                }
                queue_pane_input(pane, &step);
                if let (true, Some(client)) = (done, client) {
                    finished.push(client);
                }
            }
        }
        for client in finished {
            self.finish_command(client, true, String::new());
        }
    }
}
