//! The commands that wait, in the daemon: `arcade wait` (a condition on a pane) and `arcade
//! wait-for` (a channel). A command that waits keeps its connection open; the daemon answers it
//! when the condition comes true, or when it can never come true. Nothing here asks again and
//! again: a wait costs nothing while nothing happens, and the loop is woken by what it waits
//! for (output of the pane, a signal, a deadline).
//!
//! What a wait may take from the daemon is limited: the number of waits, the length of a line,
//! the size of a pattern, the answers a slow reader leaves queued. A wait is dropped at once when
//! its client goes, its pane closes, or the daemon stops or replaces its program.

use arcade_proto::wait::{
    EXIT_DAEMON_GONE, EXIT_ERROR, EXIT_PANE_CLOSED, EXIT_TIMEOUT, EXIT_UPGRADED, READY, TEXT,
};

use super::notices::fields;
use super::*;
use crate::channels::Got;
use crate::linewatch::TapHandle;
use crate::notify::Class;
use crate::screentext::{self, Options};

/// Waits on panes and on channels at once.
pub(super) const MAX_WAITS: usize = 256;

/// The longest pattern, in bytes.
const MAX_PATTERN: usize = 4096;

/// The most a pattern may compile to (the regular expression library's own measure).
const PATTERN_SIZE_LIMIT: usize = 1024 * 1024;

/// The shortest time between two looks at one pane's screen for a wait on the screen: a pane
/// that prints a lot is looked at fifty times a second at most.
const SCREEN_LOOK_INTERVAL: Duration = Duration::from_millis(20);

/// How much a client that does not read may have queued for it before its wait is ended, and
/// before the images of a pane are no longer queued for it.
pub(super) const BACKLOG_LIMIT: usize = 4 * 1024 * 1024;

/// What the exit code of a program is told as when the pane was closed under it: the hangup that
/// closing sends.
const CLOSED_EXIT: i32 = 128 + 1;

/// The longest time a wait may be given.
const MAX_SPAN_MS: u64 = 7 * 24 * 3600 * 1000;

/// What a wait on a pane waits for.
pub(super) enum Kind {
    /// A new line that matches; the pattern is in the pane's tap.
    Output,
    /// The text on the screen matches.
    Screen {
        regex: regex::bytes::Regex,
        /// The text must stop matching and then match again.
        fresh: bool,
        /// `fresh` and the text was seen not to match: the next match counts.
        armed: bool,
        /// The pane's count of reads when its screen was last looked at.
        seen: u64,
        last_look: Option<Instant>,
    },
    /// A notification, of this class or any.
    Notify { class: Option<Class> },
    /// No output for this long.
    Idle { span: Duration },
    /// The program of the pane ends.
    Exit,
}

pub(super) struct Wait {
    client: u64,
    pane: u64,
    kind: Kind,
    follow: bool,
    timeout_at: Option<Instant>,
    started: Instant,
}

fn compile(pattern: &str, multi_line: bool) -> Result<regex::bytes::Regex, String> {
    if pattern.is_empty() {
        return Err("the pattern is empty".to_string());
    }
    if pattern.len() > MAX_PATTERN {
        return Err(format!(
            "the pattern is too long: at most {MAX_PATTERN} bytes"
        ));
    }
    regex::bytes::RegexBuilder::new(pattern)
        .size_limit(PATTERN_SIZE_LIMIT)
        .dfa_size_limit(PATTERN_SIZE_LIMIT)
        .nest_limit(64)
        .multi_line(multi_line)
        .build()
        .map_err(|e| match e {
            regex::Error::CompiledTooBig(_) => format!(
                "the pattern is too large: it must compile to less than {PATTERN_SIZE_LIMIT} bytes"
            ),
            other => format!("the pattern is not valid: {other}"),
        })
}

fn span(text: &str, what: &str) -> Result<Duration, String> {
    let ms: u64 = text
        .parse()
        .map_err(|_| format!("{what} is not a number of milliseconds: {text:?}"))?;
    if ms == 0 || ms > MAX_SPAN_MS {
        return Err(format!("{what} must be 1 millisecond to 7 days"));
    }
    Ok(Duration::from_millis(ms))
}

impl Server {
    /// The bytes queued for a client that it has not taken yet.
    pub(super) fn backlog(&self, client: u64) -> usize {
        self.clients
            .get(&client)
            .map_or(0, |c| c.out.len() - c.out_pos)
    }

    /// Answer a command that was waiting, and let the connection go once the answer is out.
    pub(super) fn finish_command(&mut self, client: u64, ok: bool, output: String) {
        self.send(client, &ServerMessage::CommandResult { ok, output });
        if let Some(c) = self.clients.get_mut(&client)
            && !matches!(c.state, ClientState::Attached(_))
        {
            c.close_after_flush = true;
        }
    }

    fn say(&mut self, client: u64, tag: u8, text: &[u8]) {
        let mut bytes = Vec::with_capacity(text.len() + 1);
        bytes.push(tag);
        bytes.extend_from_slice(text);
        self.send(client, &ServerMessage::Output(bytes));
    }

    fn too_many(&self) -> Option<String> {
        (self.waits.len() + self.channels.waiting() >= MAX_WAITS)
            .then(|| format!("too many commands are waiting: at most {MAX_WAITS} at once"))
    }

    /// `arcade wait`: the fields are `target`, `cond` (`output`, `screen`, `notify`, `idle`
    /// or `exit`), `arg` (the pattern, the class, or the milliseconds), `fresh=1`, `follow=1`
    /// and `timeout` (milliseconds). Answers now only when it cannot register; otherwise
    /// the wait answers later.
    pub(super) fn wait_pane(&mut self, client: u64, args: &[String]) {
        if let Err(message) = self.register_wait(client, args) {
            self.finish_command(client, false, format!("{EXIT_ERROR}\t{message}"));
        }
    }

    fn register_wait(&mut self, client: u64, args: &[String]) -> Result<(), String> {
        let f = fields(args);
        if let Some(why) = self.too_many() {
            return Err(why);
        }
        let target = f.get("target").ok_or("no target pane given")?;
        let pane_id = self.resolve_target(target)?;
        let arg = f.get("arg").copied().unwrap_or("");
        let follow = f.get("follow") == Some(&"1");
        let fresh = f.get("fresh") == Some(&"1");
        let now = Instant::now();
        let timeout_at = match f.get("timeout") {
            Some(text) => Some(now + span(text, "the timeout")?),
            None => None,
        };
        let cond = f.get("cond").copied().unwrap_or("");
        if follow && !matches!(cond, "output" | "notify") {
            return Err("--follow is for --output and --notify".to_string());
        }
        if fresh && cond != "screen" {
            return Err("--fresh is for --screen".to_string());
        }
        let id = self.next_wait;
        let waker = self.waker.clone();
        let no_thread = cond == "output"
            && super::upgrade::injected_fault(&self.socket_path, &["tap-thread"]).is_some();
        let pane = self.panes.get_mut(&pane_id).ok_or("no such pane")?;
        let at_line_start = pane.at_line_start;
        if pane.dead && cond != "exit" && cond != "screen" {
            let message = format!(
                "the program of pane {pane_id} ended: nothing more will come (use respawn-pane to start it again)"
            );
            self.finish_command(client, false, format!("{EXIT_PANE_CLOSED}\t{message}"));
            return Ok(());
        }
        let kind = match cond {
            "output" => {
                let regex = compile(arg, false)?;
                if pane.tap.is_none() {
                    let spawned = if no_thread {
                        Err(io::Error::other("made on purpose by a test"))
                    } else {
                        TapHandle::spawn(waker.clone(), !at_line_start)
                    };
                    pane.tap = Some(spawned.map_err(|e| {
                        format!(
                            "the thread that reads the lines of the pane could not be started: {e}"
                        )
                    })?);
                }
                if let Some(tap) = pane.tap.as_mut() {
                    tap.add(id, regex);
                }
                Kind::Output
            }
            "screen" => Kind::Screen {
                regex: compile(arg, true)?,
                fresh,
                armed: !fresh,
                seen: pane.output_seq,
                last_look: None,
            },
            "notify" => Kind::Notify {
                class: if arg.is_empty() {
                    None
                } else {
                    Some(Class::parse(arg).ok_or_else(|| {
                        format!("unknown class {arg:?}: use info, input, approval or error")
                    })?)
                },
            },
            "idle" => Kind::Idle {
                span: span(arg, "the idle time")?,
            },
            "exit" => Kind::Exit,
            other => return Err(format!("unknown condition {other:?}")),
        };
        self.next_wait += 1;
        self.waits.insert(
            id,
            Wait {
                client,
                pane: pane_id,
                kind,
                follow,
                timeout_at,
                started: now,
            },
        );
        // From here on nothing the pane does is missed.
        self.say(client, READY, b"");
        // The screen is looked at once, at the start.
        self.look_at_screen(id, true);
        // A program that ended is not coming back: what it said is all there is.
        let dead = self
            .panes
            .get(&pane_id)
            .and_then(|p| p.dead.then_some(p.exit_code));
        if let (Some(code), true) = (dead, self.waits.contains_key(&id)) {
            if cond == "exit" {
                let line = format!("{}\n", code.unwrap_or(CLOSED_EXIT));
                self.say(client, TEXT, line.as_bytes());
                self.finish_wait(id, Ok(()));
            } else {
                self.finish_wait(
                    id,
                    Err((
                        EXIT_PANE_CLOSED,
                        "the program of the pane ended before the condition came true".to_string(),
                    )),
                );
            }
        }
        Ok(())
    }

    /// Look at the screen for the wait `id` (a wait on a screen); an answer when it matches.
    /// `now` says that the time since the last look does not matter.
    fn look_at_screen(&mut self, id: u64, now: bool) {
        let Some(wait) = self.waits.get_mut(&id) else {
            return;
        };
        let Kind::Screen {
            regex,
            fresh,
            armed,
            seen,
            last_look,
        } = &mut wait.kind
        else {
            return;
        };
        let Some(pane) = self.panes.get(&wait.pane) else {
            return;
        };
        let at = Instant::now();
        if !now && last_look.is_some_and(|t| at < t + SCREEN_LOOK_INTERVAL) {
            return;
        }
        *seen = pane.output_seq;
        *last_look = Some(at);
        let text = screentext::capture(&pane.term, &Options::default());
        let found = regex.find(text.as_bytes());
        if *fresh && !*armed {
            *armed = found.is_none();
            return;
        }
        let Some(found) = found else {
            return;
        };
        // The line the match starts on.
        let bytes = text.as_bytes();
        let from = bytes[..found.start()]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| i + 1);
        let to = bytes[found.start()..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| found.start() + i);
        let mut line = bytes[from..to].to_vec();
        line.push(b'\n');
        let client = wait.client;
        self.say(client, TEXT, &line);
        self.finish_wait(id, Ok(()));
    }

    /// End a wait: forget it, and answer its client.
    fn finish_wait(&mut self, id: u64, result: Result<(), (u8, String)>) {
        let Some(wait) = self.waits.remove(&id) else {
            return;
        };
        if matches!(wait.kind, Kind::Output)
            && let Some(pane) = self.panes.get_mut(&wait.pane)
            && let Some(tap) = pane.tap.as_mut()
            && tap.remove(id)
        {
            pane.tap = None;
        }
        match result {
            Ok(()) => self.finish_command(wait.client, true, String::new()),
            Err((code, message)) => {
                self.finish_command(wait.client, false, format!("{code}\t{message}"));
            }
        }
    }

    /// Give the lines that matched to the waits they are for.
    fn deliver_hits(&mut self, pane_id: u64) {
        let hits = self
            .panes
            .get_mut(&pane_id)
            .and_then(|p| p.tap.as_mut())
            .map(TapHandle::take_hits)
            .unwrap_or_default();
        for (id, line) in hits {
            // A wait that was answered by an earlier line of this batch takes no more.
            let Some(wait) = self.waits.get(&id) else {
                continue;
            };
            let (client, follow) = (wait.client, wait.follow);
            let mut text = String::from_utf8_lossy(&line).into_owned().into_bytes();
            text.push(b'\n');
            self.say(client, TEXT, &text);
            if !follow {
                self.finish_wait(id, Ok(()));
            } else if self.backlog(client) > BACKLOG_LIMIT {
                self.finish_wait(
                    id,
                    Err((
                        EXIT_ERROR,
                        "the lines that matched were not read fast enough: the wait ended"
                            .to_string(),
                    )),
                );
            }
        }
    }

    /// The thread that matches the lines of a pane could not keep up with the pane and bytes
    /// were not read: the waits on its output cannot be trusted any more, and end with an error.
    fn end_lagging_waits(&mut self, pane_id: u64) {
        if !self
            .panes
            .get(&pane_id)
            .and_then(|p| p.tap.as_ref())
            .is_some_and(TapHandle::lagged)
        {
            return;
        }
        let ids: Vec<u64> = self
            .waits
            .iter()
            .filter(|(_, w)| w.pane == pane_id && matches!(w.kind, Kind::Output))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.finish_wait(
                id,
                Err((
                    EXIT_ERROR,
                    "the pane printed faster than the wait could read: lines were missed, the wait ended"
                        .to_string(),
                )),
            );
        }
    }

    /// A notification came to a pane (its program, or `arcade notify`): the waits for it.
    pub(super) fn waits_signal(&mut self, pane: u64, class: Class, title: &str, message: &str) {
        if self.waits.is_empty() {
            return;
        }
        let what = match (title.is_empty(), message.is_empty()) {
            (false, false) => format!("{title}: {message}"),
            (false, true) => title.to_string(),
            _ => message.to_string(),
        };
        let line = format!("{}\t{what}\n", class.name());
        let ids: Vec<u64> = self
            .waits
            .iter()
            .filter(|(_, w)| {
                w.pane == pane
                    && matches!(&w.kind, Kind::Notify { class: want } if want.is_none_or(|c| c == class))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let Some(wait) = self.waits.get(&id) else {
                continue;
            };
            let (client, follow) = (wait.client, wait.follow);
            self.say(client, TEXT, line.as_bytes());
            if !follow {
                self.finish_wait(id, Ok(()));
            } else if self.backlog(client) > BACKLOG_LIMIT {
                self.finish_wait(
                    id,
                    Err((
                        EXIT_ERROR,
                        "the notifications were not read fast enough: the wait ended".to_string(),
                    )),
                );
            }
        }
    }

    /// Once in every turn of the loop, after the panes were read: the lines that matched, the
    /// screens that changed, the times that ran out.
    pub(super) fn wake_waits(&mut self) {
        if self.waits.is_empty() {
            return;
        }
        let tapped: Vec<u64> = self
            .panes
            .iter()
            .filter(|(_, p)| p.tap.is_some())
            .map(|(id, _)| *id)
            .collect();
        for pane in tapped {
            self.deliver_hits(pane);
            self.end_lagging_waits(pane);
        }
        let now = Instant::now();
        let mut screens = Vec::new();
        let mut ended: Vec<(u64, (u8, String))> = Vec::new();
        for (id, wait) in &self.waits {
            if wait.timeout_at.is_some_and(|t| now >= t) {
                ended.push((*id, (EXIT_TIMEOUT, "timed out".to_string())));
                continue;
            }
            let Some(pane) = self.panes.get(&wait.pane) else {
                continue;
            };
            match &wait.kind {
                Kind::Screen { seen, .. } if *seen != pane.output_seq => screens.push(*id),
                Kind::Idle { span } if now >= pane.last_output.max(wait.started) + *span => {
                    ended.push((*id, (0, String::new())));
                }
                _ => {}
            }
        }
        for id in screens {
            self.look_at_screen(id, false);
        }
        for (id, (code, message)) in ended {
            let result = if code == 0 {
                Ok(())
            } else {
                Err((code, message))
            };
            self.finish_wait(id, result);
        }
    }

    /// The soonest time a wait needs the loop to wake for.
    pub(super) fn waits_deadline(&self) -> Option<Instant> {
        let mut soonest: Option<Instant> = None;
        let mut consider = |t: Instant| soonest = Some(soonest.map_or(t, |s| s.min(t)));
        for wait in self.waits.values() {
            if let Some(t) = wait.timeout_at {
                consider(t);
            }
            let Some(pane) = self.panes.get(&wait.pane) else {
                continue;
            };
            match &wait.kind {
                Kind::Idle { span } => consider(pane.last_output.max(wait.started) + *span),
                Kind::Screen {
                    seen, last_look, ..
                } if *seen != pane.output_seq => {
                    consider(last_look.map_or_else(Instant::now, |t| t + SCREEN_LOOK_INTERVAL));
                }
                _ => {}
            }
        }
        soonest
    }

    /// A pane is going: end the waits on it. A wait on the exit of its program gets the code; a
    /// wait on the screen looks once more; the others are told the pane closed. `exit_code` is
    /// `None` when the pane was closed before its program ended.
    pub(super) fn end_pane_waits(&mut self, pane_id: u64, exit_code: Option<i32>) {
        let ids: Vec<u64> = self
            .waits
            .iter()
            .filter(|(_, w)| w.pane == pane_id)
            .map(|(id, _)| *id)
            .collect();
        if ids.is_empty() {
            return;
        }
        if let Some(tap) = self.panes.get_mut(&pane_id).and_then(|p| p.tap.as_mut()) {
            tap.flush();
        }
        self.deliver_hits(pane_id);
        for id in &ids {
            self.look_at_screen(*id, true);
        }
        for id in ids {
            let Some(wait) = self.waits.get(&id) else {
                continue;
            };
            if matches!(wait.kind, Kind::Exit) {
                let client = wait.client;
                let line = format!("{}\n", exit_code.unwrap_or(CLOSED_EXIT));
                self.say(client, TEXT, line.as_bytes());
                self.finish_wait(id, Ok(()));
            } else {
                self.finish_wait(
                    id,
                    Err((
                        EXIT_PANE_CLOSED,
                        "the pane closed before the condition came true".to_string(),
                    )),
                );
            }
        }
    }

    /// A client went away: everything it waited for is let go.
    pub(super) fn forget_client_waits(&mut self, client: u64) {
        let ids: Vec<u64> = self
            .waits
            .iter()
            .filter(|(_, w)| w.client == client)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            // The client is gone: finishing answers nobody, and drops the pattern from the pane.
            self.finish_wait(id, Ok(()));
        }
        self.channels.forget_client(client);
    }

    /// The daemon stops or replaces its program: every wait is told, with a code that says so.
    pub(super) fn end_all_waits(&mut self, code: u8, message: &str) {
        let ids: Vec<u64> = self.waits.keys().copied().collect();
        for id in ids {
            self.finish_wait(id, Err((code, message.to_string())));
        }
        for client in self.channels.take_all_waiting() {
            self.finish_command(client, false, format!("{code}\t{message}"));
        }
        for pane in self.panes.values_mut() {
            pane.tap = None;
        }
    }

    pub(super) fn end_all_waits_for_stop(&mut self) {
        self.end_all_waits(EXIT_DAEMON_GONE, "the daemon is stopping");
    }

    pub(super) fn end_all_waits_for_upgrade(&mut self) {
        self.end_all_waits(
            EXIT_UPGRADED,
            "the daemon is replacing its program (arcade upgrade): the wait did not carry over; run it again",
        );
    }

    /// `arcade wait-for`: `waitfor.wait`, `waitfor.signal`, `waitfor.lock` and `waitfor.unlock`,
    /// each with the name of the channel. Answers now unless the command has to wait.
    pub(super) fn wait_channel(&mut self, client: u64, name: &str, args: &[String]) {
        let Some(channel) = args.first() else {
            self.finish_command(client, false, format!("{EXIT_ERROR}\tno channel given"));
            return;
        };
        let result: Result<Option<()>, String> = match name {
            "waitfor.wait" | "waitfor.lock" => match self.too_many() {
                Some(why) => Err(why),
                None => {
                    let got = if name == "waitfor.wait" {
                        self.channels.wait(channel, client)
                    } else {
                        self.channels.lock(channel, client)
                    };
                    got.map(|got| (got == Got::Now).then_some(()))
                }
            },
            "waitfor.signal" => self.channels.signal(channel).map(|released| {
                for client in released {
                    self.finish_command(client, true, String::new());
                }
                Some(())
            }),
            "waitfor.unlock" => self.channels.unlock(channel).map(|next| {
                if let Some(next) = next {
                    self.finish_command(next, true, String::new());
                }
                Some(())
            }),
            _ => Err(format!("unknown command {name}")),
        };
        match result {
            Ok(Some(())) => self.finish_command(client, true, String::new()),
            // Waits for the channel: answered when it lets go.
            Ok(None) => {}
            Err(why) => self.finish_command(client, false, format!("{EXIT_ERROR}\t{why}")),
        }
    }

    /// `server.waits`: how many waits the daemon holds, for the tests and for a person who wants
    /// to know: waits on panes, commands that wait on channels, channels, panes with a tap.
    pub(super) fn waits_status(&self) -> String {
        format!(
            "waits {} channel-waits {} channels {} taps {}",
            self.waits.len(),
            self.channels.waiting(),
            self.channels.count(),
            self.panes.values().filter(|p| p.tap.is_some()).count()
        )
    }
}
