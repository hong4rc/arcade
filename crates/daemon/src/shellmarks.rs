//! The marks a shell prompt leaves in a pane's output (OSC 133): where a prompt starts (`A`),
//! where what is typed starts (`B`), where the command starts to run (`C`) and where it ends
//! with its exit code (`D`). A pane whose shell sends none never has any of them. Nothing here
//! knows which program is running: only the marks are read.

use std::time::{Duration, Instant};

/// One mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    PromptStart,
    InputStart,
    CommandStart,
    /// The command ended; the exit code when the shell gave one.
    CommandEnd(Option<i32>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Osc,
    OscEscape,
}

/// The four bytes that start every mark.
const START: &[u8] = b"\x1b]133;";

static START_FINDER: std::sync::LazyLock<memchr::memmem::Finder<'static>> =
    std::sync::LazyLock::new(|| memchr::memmem::Finder::new(START));

/// The longest payload of an OSC that is kept; a longer one (a long title) is not a mark.
const PAYLOAD_LIMIT: usize = 32;

/// Finds the marks in a pane's output as it comes, across the cuts between reads.
#[derive(Debug, Default)]
pub struct Scanner {
    state: State,
    payload: Vec<u8>,
    too_long: bool,
    /// The start of a mark that the last read ended in the middle of.
    start: Vec<u8>,
}

impl Scanner {
    /// Add `bytes`, and push the marks they hold on `out`. Returns whether anything but marks
    /// comes after the last mark that ended in them (all of them when none ended): what the
    /// program printed after the marks, so that the start of a command and the output of the
    /// command that follows it in the same read are told apart from a start alone.
    ///
    /// Most output holds no mark, so while none is under way the bytes are only searched for the
    /// four bytes that start one (`ESC ] 133 ;`) with a fast substring search, and nothing is
    /// looked at one by one; only the text of a mark itself goes through the state machine.
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<Mark>) -> bool {
        let mut i = 0;
        let mut after_marks = 0;
        while i < bytes.len() {
            if self.state != State::Ground {
                i += self.feed_mark_text(&bytes[i..], out);
                if self.state == State::Ground {
                    after_marks = i;
                }
                continue;
            }
            let rest = &bytes[i..];
            if !self.start.is_empty() {
                // The start of a mark came at the end of the last read: does this one finish it?
                let have = self.start.len();
                let need = START.len() - have;
                let n = need.min(rest.len());
                if rest[..n] == START[have..have + n] {
                    self.start.extend_from_slice(&rest[..n]);
                    i += n;
                    if self.start.len() == START.len() {
                        self.start.clear();
                        self.begin_mark_text();
                    }
                    continue;
                }
                self.start.clear();
            }
            match START_FINDER.find(rest) {
                Some(at) => {
                    i += at + START.len();
                    self.begin_mark_text();
                }
                None => {
                    // The longest start of a mark that the read ends with waits for the next one.
                    if let Some(k) = (1..START.len())
                        .rev()
                        .find(|k| rest.ends_with(&START[..*k]))
                    {
                        self.start.extend_from_slice(&START[..k]);
                    }
                    return after_marks < bytes.len();
                }
            }
        }
        after_marks < bytes.len()
    }

    fn begin_mark_text(&mut self) {
        self.payload.clear();
        self.payload.extend_from_slice(b"133;");
        self.too_long = false;
        self.state = State::Osc;
    }

    /// Read the text of a mark up to its end; returns how many bytes were used.
    fn feed_mark_text(&mut self, bytes: &[u8], out: &mut Vec<Mark>) -> usize {
        for (n, &b) in bytes.iter().enumerate() {
            match self.state {
                State::Osc => match b {
                    0x07 => {
                        self.finish(out);
                        return n + 1;
                    }
                    0x1b => self.state = State::OscEscape,
                    _ => {
                        if self.payload.len() < PAYLOAD_LIMIT {
                            self.payload.push(b);
                        } else {
                            self.too_long = true;
                        }
                    }
                },
                State::OscEscape => {
                    if b == b'\\' {
                        self.finish(out);
                        return n + 1;
                    }
                    // Anything else ends the text without making a mark.
                    self.state = State::Ground;
                    return n;
                }
                State::Ground => return n,
            }
        }
        bytes.len()
    }

    fn finish(&mut self, out: &mut Vec<Mark>) {
        self.state = State::Ground;
        if self.too_long {
            return;
        }
        let Some(rest) = self.payload.strip_prefix(b"133;") else {
            return;
        };
        let mut parts = rest.split(|b| *b == b';');
        let mark = match parts.next() {
            Some(b"A") => Mark::PromptStart,
            Some(b"B") => Mark::InputStart,
            Some(b"C") => Mark::CommandStart,
            Some(b"D") => Mark::CommandEnd(
                parts
                    .next()
                    .and_then(|c| std::str::from_utf8(c).ok())
                    .and_then(|c| c.parse().ok()),
            ),
            _ => return,
        };
        out.push(mark);
    }
}

/// What a pane's shell says about the command that runs in it.
#[derive(Debug, Default)]
pub struct Track {
    pub scanner: Scanner,
    /// When the command that runs now started (mark `C`), until its end.
    pub running_since: Option<Instant>,
    /// The running mark is shown on the tab now (as far as the bar was last told).
    pub running_shown: bool,
    /// When the command that runs now last printed something (none yet: `None`).
    pub last_output: Option<Instant>,
    /// The command that runs now has made a progress report of its own (`OSC 9;4`): it says
    /// itself when it works and when it waits, so that it runs is no longer told. A coding agent
    /// runs for hours, most of it waiting for you.
    pub reports_itself: bool,
    /// How a command that took long ended while nobody looked at the pane: `true` for exit code
    /// 0. Stays until the pane is looked at, a key is typed into it, or another command starts.
    pub finished: Option<bool>,
}

/// The two times that decide what a pane shows; zero turns a state off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    /// How long a command runs before the tab says so.
    pub running_after: Duration,
    /// How long a command may print nothing and still be told as running; zero tells it
    /// whatever it prints. A program that waits (`caffeinate`, an idle ssh or editor) prints
    /// nothing, and is not shown as running.
    pub running_quiet: Duration,
    /// How long a command has to run for its end to be left on the tab of a pane out of sight.
    pub finished_after: Duration,
}

impl Track {
    /// A mark came at `now`; `seen` is whether the pane is looked at. Returns whether what the
    /// tab shows changed.
    pub fn mark(&mut self, mark: Mark, now: Instant, seen: bool, limits: Thresholds) -> bool {
        match mark {
            Mark::CommandStart => {
                let changed = self.finished.take().is_some();
                self.running_since = Some(now);
                self.running_shown = false;
                self.last_output = None;
                self.reports_itself = false;
                changed
            }
            Mark::CommandEnd(code) => self.end(now, Some(code.unwrap_or(0) == 0), seen, limits),
            // A prompt after a command that gave no end mark ends it too, with no result.
            Mark::PromptStart => self.end(now, None, seen, limits),
            Mark::InputStart => false,
        }
    }

    fn end(&mut self, now: Instant, ok: Option<bool>, seen: bool, limits: Thresholds) -> bool {
        let Some(since) = self.running_since.take() else {
            return false;
        };
        let shown = std::mem::take(&mut self.running_shown) && !self.reports_itself;
        self.reports_itself = false;
        self.last_output = None;
        let long = !limits.finished_after.is_zero()
            && now.saturating_duration_since(since) >= limits.finished_after;
        if let (true, false, Some(ok)) = (long, seen, ok) {
            self.finished = Some(ok);
            return true;
        }
        shown
    }

    /// The program in the pane made a progress report. Returns whether what the tab shows
    /// changed: the running mark of its command, if it was shown, goes.
    pub fn program_reported(&mut self) -> bool {
        if self.running_since.is_none() || self.reports_itself {
            return false;
        }
        self.reports_itself = true;
        self.running_shown
    }

    /// The program in the pane printed something at `now`.
    pub fn printed(&mut self, now: Instant) {
        if self.running_since.is_some() {
            self.last_output = Some(now);
        }
    }

    /// Whether the running mark shows at `now`: the command has run for `running_after`, says
    /// nothing of itself, and printed something in the last `running_quiet`.
    pub fn is_running(&self, now: Instant, limits: Thresholds) -> bool {
        !limits.running_after.is_zero()
            && !self.reports_itself
            && self
                .running_since
                .is_some_and(|t| now.saturating_duration_since(t) >= limits.running_after)
            && (limits.running_quiet.is_zero()
                || self
                    .last_output
                    .is_some_and(|t| now.saturating_duration_since(t) < limits.running_quiet))
    }

    /// When the running mark is next to come or go, against what the bar was last told
    /// (`running_shown`): `now` when it differs already. `None` when nothing but new output
    /// can change it.
    pub fn running_change_due(&self, now: Instant, limits: Thresholds) -> Option<Instant> {
        let since = self
            .running_since
            .filter(|_| !self.reports_itself && !limits.running_after.is_zero())?;
        if self.is_running(now, limits) != self.running_shown {
            return Some(now);
        }
        let quiet = limits.running_quiet;
        if self.running_shown {
            // It goes when the command has printed nothing for long enough.
            return (!quiet.is_zero())
                .then(|| self.last_output.map(|t| t + quiet))
                .flatten();
        }
        let at = since + limits.running_after;
        if at <= now {
            // Long enough, but quiet: only new output brings the mark.
            return None;
        }
        if quiet.is_zero() {
            return Some(at);
        }
        self.last_output.filter(|t| *t + quiet > at).map(|_| at)
    }
}

/// How long, in words a list can carry: `45s`, `1m20s`, `2h05m`.
pub fn duration_words(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(chunks: &[&[u8]]) -> Vec<Mark> {
        let mut scanner = Scanner::default();
        let mut out = Vec::new();
        for c in chunks {
            scanner.feed(c, &mut out);
        }
        out
    }

    /// The times of the tests before the quiet rule: a command is told as running whatever it
    /// prints.
    const LIMITS: Thresholds = Thresholds {
        running_after: Duration::from_secs(2),
        running_quiet: Duration::ZERO,
        finished_after: Duration::from_secs(10),
    };

    const QUIET: Thresholds = Thresholds {
        running_quiet: Duration::from_secs(30),
        ..LIMITS
    };

    #[test]
    fn the_scanner_tells_output_after_the_last_mark_from_marks_alone() {
        let mut scanner = Scanner::default();
        let mut out = Vec::new();
        // The start of a command alone, as `caffeinate` leaves it: nothing printed after it.
        assert!(!scanner.feed(b"\x1b]133;C\x1b\\", &mut out));
        // The start and the command's first output in one read.
        assert!(scanner.feed(b"\x1b]133;C\x07hello\r\n", &mut out));
        // Plain output.
        assert!(scanner.feed(b"more\r\n", &mut out));
        // Output, then a mark that ends the read.
        assert!(!scanner.feed(b"echo\r\n\x1b]133;C\x07", &mut out));
        // A mark cut in two between reads: the second read ends it with nothing after.
        assert!(scanner.feed(b"x\x1b]133;", &mut out));
        assert!(!scanner.feed(b"C\x07", &mut out));
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn a_command_that_prints_nothing_is_not_told_as_running() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut track = Track::default();
        track.mark(Mark::CommandStart, t0, false, QUIET);
        // `caffeinate`: it runs for ever and prints nothing, so the mark never comes and no
        // timer is asked for.
        assert!(!track.is_running(at(5), QUIET));
        assert!(!track.is_running(at(3600), QUIET));
        assert_eq!(track.running_change_due(at(0), QUIET), None);
        assert_eq!(track.running_change_due(at(5), QUIET), None);
    }

    #[test]
    fn a_command_is_running_while_it_prints_and_stops_being_after_a_quiet_spell() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut track = Track::default();
        track.mark(Mark::CommandStart, t0, false, QUIET);
        track.printed(at(1));
        // Printed within the quiet time: the mark comes once the command has run two seconds.
        assert!(!track.is_running(at(1), QUIET));
        assert_eq!(track.running_change_due(at(1), QUIET), Some(at(2)));
        assert!(track.is_running(at(2), QUIET));
        assert_eq!(track.running_change_due(at(2), QUIET), Some(at(2)));
        track.running_shown = true;
        // Shown: it goes 30 seconds after the last output.
        assert_eq!(track.running_change_due(at(2), QUIET), Some(at(31)));
        assert!(track.is_running(at(30), QUIET));
        assert!(!track.is_running(at(31), QUIET));
        assert_eq!(track.running_change_due(at(31), QUIET), Some(at(31)));
        track.running_shown = false;
        assert_eq!(track.running_change_due(at(31), QUIET), None);
        // It prints again: the mark is back at once.
        track.printed(at(100));
        assert!(track.is_running(at(100), QUIET));
        assert_eq!(track.running_change_due(at(100), QUIET), Some(at(100)));
        // A new command starts with nothing printed.
        track.mark(Mark::CommandEnd(Some(0)), at(101), true, QUIET);
        track.mark(Mark::CommandStart, at(102), false, QUIET);
        assert_eq!(track.last_output, None);
        assert!(!track.is_running(at(110), QUIET));
        // Output between commands (the prompt, what is typed) is not the command's.
        let mut idle = Track::default();
        idle.printed(at(1));
        assert_eq!(idle.last_output, None);
    }

    #[test]
    fn a_quiet_long_command_still_leaves_its_end_on_the_tab() {
        let t0 = Instant::now();
        let mut track = Track::default();
        track.mark(Mark::CommandStart, t0, false, QUIET);
        assert!(track.mark(
            Mark::CommandEnd(Some(0)),
            t0 + Duration::from_secs(60),
            false,
            QUIET
        ));
        assert_eq!(track.finished, Some(true));
    }

    #[test]
    fn the_four_marks_are_found_with_either_ending_and_the_exit_code() {
        let found = marks(&[
            b"\x1b]133;A\x1b\\$ \x1b]133;B\x07ls\r\n\x1b]133;C\x1b\\out\x1b]133;D;3\x07\x1b]133;D\x1b\\",
        ]);
        assert_eq!(
            found,
            [
                Mark::PromptStart,
                Mark::InputStart,
                Mark::CommandStart,
                Mark::CommandEnd(Some(3)),
                Mark::CommandEnd(None)
            ]
        );
    }

    #[test]
    fn a_mark_cut_between_two_reads_is_still_found_and_other_sequences_are_not_marks() {
        assert_eq!(
            marks(&[b"x\x1b", b"]13", b"3;C\x1b", b"\\"]),
            [Mark::CommandStart]
        );
        // A title, a colour query, a long OSC and a bare escape are no marks.
        let long = format!("\x1b]0;{}\x07", "t".repeat(200));
        assert!(
            marks(&[
                b"\x1b]0;title\x07\x1b[31m\x1b]133;X\x07",
                long.as_bytes(),
                b"\x1b\x1b]133\x07"
            ])
            .is_empty()
        );
        // A mark right after a long OSC still counts.
        assert_eq!(
            marks(&[long.as_bytes(), b"\x1b]133;C\x07"]),
            [Mark::CommandStart]
        );
    }

    #[test]
    fn a_stream_is_cut_at_every_point_and_gives_the_same_marks() {
        let stream: &[u8] = b"plain\x1b[31mred\x1b[0m\x1b]133;A\x07ls\x1b]133;C\x1b\\out\x1b]0;title\x07\x1b]133;D;3\x07\x1b]13\x1b]133;B\x07tail\x1b";
        let mut whole = Vec::new();
        Scanner::default().feed(stream, &mut whole);
        assert_eq!(
            whole,
            [
                Mark::PromptStart,
                Mark::CommandStart,
                Mark::CommandEnd(Some(3)),
                Mark::InputStart
            ]
        );
        for cut in 0..=stream.len() {
            let mut scanner = Scanner::default();
            let mut got = Vec::new();
            scanner.feed(&stream[..cut], &mut got);
            scanner.feed(&stream[cut..], &mut got);
            assert_eq!(got, whole, "cut at {cut}");
        }
        // One byte at a time.
        let mut scanner = Scanner::default();
        let mut got = Vec::new();
        for b in stream {
            scanner.feed(std::slice::from_ref(b), &mut got);
        }
        assert_eq!(got, whole);
    }

    #[test]
    fn a_command_that_ran_long_out_of_sight_leaves_its_result_and_a_short_one_nothing() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut track = Track::default();
        track.mark(Mark::CommandStart, at(0), false, LIMITS);
        assert!(!track.is_running(at(1), LIMITS));
        assert!(track.is_running(at(2), LIMITS));
        track.mark(Mark::CommandEnd(Some(0)), at(12), false, LIMITS);
        assert_eq!(track.finished, Some(true));
        // The next command starts clean; a failure is told apart; a short one leaves nothing.
        track.mark(Mark::CommandStart, at(20), false, LIMITS);
        assert_eq!(track.finished, None);
        track.mark(Mark::CommandEnd(Some(1)), at(40), false, LIMITS);
        assert_eq!(track.finished, Some(false));
        track.mark(Mark::CommandStart, at(50), false, LIMITS);
        track.mark(Mark::CommandEnd(Some(1)), at(52), false, LIMITS);
        assert_eq!(track.finished, None);
        // One that ends while the pane is looked at leaves nothing either.
        track.mark(Mark::CommandStart, at(60), true, LIMITS);
        track.mark(Mark::CommandEnd(Some(0)), at(100), true, LIMITS);
        assert_eq!(track.finished, None);
        // A prompt with no end mark ends the running state and leaves no result.
        track.mark(Mark::CommandStart, at(110), false, LIMITS);
        track.mark(Mark::PromptStart, at(150), false, LIMITS);
        assert!(track.running_since.is_none() && track.finished.is_none());
    }

    #[test]
    fn a_command_that_reports_its_own_progress_is_not_told_as_running() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut track = Track::default();
        // A report with no command under way (a program started before the marks) changes
        // nothing.
        assert!(!track.program_reported());
        track.mark(Mark::CommandStart, at(0), false, LIMITS);
        assert!(track.is_running(at(5), LIMITS));
        track.running_shown = true;
        // Its first report takes the shown mark away; later ones change nothing more.
        assert!(track.program_reported());
        assert!(!track.program_reported());
        assert!(!track.is_running(at(3600), LIMITS));
        // When it ends, its result is still left on a pane out of sight.
        track.mark(Mark::CommandEnd(Some(0)), at(3600), false, LIMITS);
        assert_eq!(track.finished, Some(true));
        assert!(!track.reports_itself);
        // The next command is told as running again until it reports.
        track.mark(Mark::CommandStart, at(3700), false, LIMITS);
        assert!(track.is_running(at(3705), LIMITS));
    }

    #[test]
    fn zero_turns_each_state_off() {
        let t0 = Instant::now();
        let off = Thresholds {
            running_after: Duration::ZERO,
            running_quiet: Duration::ZERO,
            finished_after: Duration::ZERO,
        };
        let mut track = Track::default();
        track.mark(Mark::CommandStart, t0, false, off);
        assert!(!track.is_running(t0 + Duration::from_secs(99), off));
        track.mark(
            Mark::CommandEnd(Some(1)),
            t0 + Duration::from_secs(99),
            false,
            off,
        );
        assert_eq!(track.finished, None);
    }

    #[test]
    fn durations_are_written_in_words() {
        assert_eq!(duration_words(Duration::from_secs(45)), "45s");
        assert_eq!(duration_words(Duration::from_secs(80)), "1m20s");
        assert_eq!(duration_words(Duration::from_secs(7500)), "2h05m");
    }
}
