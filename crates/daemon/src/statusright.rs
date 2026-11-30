//! The right side of the status bar: a text made of fields (`[status] right`), empty by default.
//!
//! Nothing here runs unless the text uses a field: a figure of the machine is looked at only when
//! the text asks for it, at the chosen interval (5 seconds unless set, never less than 1), and
//! the daemon's loop is given one more deadline, the next look, and no other wake-up. A command
//! field runs a shell command from time to time on a thread of its own, with a time limit (a
//! command that takes longer is killed and the value from before stays) and never twice at once.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::pipeout::Running;
use crate::sysstat::{self, CpuSampler};

/// The shortest interval, for the figures and for a command.
pub const MIN_INTERVAL: Duration = Duration::from_secs(1);
/// How often the figures are looked at unless the configuration says.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(5);
/// How often a command runs unless the configuration says.
pub const DEFAULT_COMMAND_INTERVAL: Duration = Duration::from_secs(10);
/// How long a command may run unless the configuration says.
pub const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
/// The longest the text is, in characters.
const MAX_TEXT: usize = 200;
/// How much of a command's output is read: its first line is the value.
const MAX_OUTPUT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plain {
    Cpu,
    Memory,
    Load,
    Time,
    Host,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Text(String),
    Field(Plain),
    Command(String),
}

/// A text with `{field}` places: `{cpu}`, `{memory}`, `{load}`, `{time}`, `{host}` and
/// `{command:<name>}`. Write `{{` and `}}` for a brace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    parts: Vec<Part>,
}

impl Template {
    pub fn parse(source: &str) -> Result<Template, String> {
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                    text.push('{');
                }
                '}' if chars.peek() == Some(&'}') => {
                    chars.next();
                    text.push('}');
                }
                '}' => return Err("a lone } (write }} for a brace)".to_string()),
                '{' => {
                    let mut word = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(c) => word.push(c),
                            None => return Err("a { that is not closed".to_string()),
                        }
                    }
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    parts.push(match word.as_str() {
                        "cpu" => Part::Field(Plain::Cpu),
                        "memory" => Part::Field(Plain::Memory),
                        "load" => Part::Field(Plain::Load),
                        "time" => Part::Field(Plain::Time),
                        "host" => Part::Field(Plain::Host),
                        other => match other.strip_prefix("command:") {
                            Some(name) if !name.is_empty() => Part::Command(name.to_string()),
                            _ => {
                                return Err(format!(
                                    "no field {{{other}}} here (the fields are cpu, memory, load, time, host and command:<name>)"
                                ));
                            }
                        },
                    });
                }
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(Template { parts })
    }

    fn uses(&self, field: Plain) -> bool {
        self.parts.contains(&Part::Field(field))
    }

    /// The names of the commands the text uses.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|p| match p {
            Part::Command(n) => Some(n.as_str()),
            _ => None,
        })
    }
}

/// A command whose first line of output is a value for the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: String,
    pub run: String,
    pub interval: Duration,
    pub timeout: Duration,
}

/// What `[status]` says about the right side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RightConfig {
    /// `None` when `right` is empty or not set: the bar is as it always was.
    pub template: Option<Template>,
    pub time_format: String,
    pub interval: Duration,
    pub commands: Vec<CommandSpec>,
}

impl Default for RightConfig {
    fn default() -> Self {
        RightConfig {
            template: None,
            time_format: "%H:%M".to_string(),
            interval: DEFAULT_INTERVAL,
            commands: Vec::new(),
        }
    }
}

/// `5s`, `1m`, `2h`, or a bare number of seconds.
pub fn parse_duration(text: &str) -> Result<Duration, String> {
    let bad = || format!("not a time: {text:?} (write it as 5s, 1m or 2h)");
    let text = text.trim();
    let (digits, unit) = match text.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((at, _)) => text.split_at(at),
        None => (text, "s"),
    };
    let n: u64 = digits.parse().map_err(|_| bad())?;
    let seconds = match unit {
        "s" => n,
        "m" => n.checked_mul(60).ok_or_else(bad)?,
        "h" => n.checked_mul(3600).ok_or_else(bad)?,
        _ => return Err(bad()),
    };
    Ok(Duration::from_secs(seconds))
}

#[derive(Default)]
struct Slot {
    value: String,
    running: bool,
    fresh: bool,
}

/// What the threads of the commands hand back.
struct Shared {
    slots: Mutex<Vec<Slot>>,
}

/// The text of the right side, kept up to date at its own pace.
pub struct Engine {
    config: RightConfig,
    cpu: CpuSampler,
    cpu_value: Option<f64>,
    host: String,
    shared: Arc<Shared>,
    running: Running,
    waker: Option<Arc<mio::Waker>>,
    next_look: Option<Instant>,
    next_run: Vec<Instant>,
    text: String,
}

impl Engine {
    /// The commands this engine starts are entered in `running`, so that the daemon can end them.
    pub fn with_running(mut self, running: Running) -> Engine {
        self.running = running;
        self
    }

    pub fn new(config: &RightConfig, waker: Option<Arc<mio::Waker>>) -> Engine {
        let now = Instant::now();
        let active = config.template.is_some();
        let host = match &config.template {
            Some(t) if t.uses(Plain::Host) => sysstat::host_name(),
            _ => String::new(),
        };
        let mut engine = Engine {
            config: config.clone(),
            cpu: CpuSampler::default(),
            cpu_value: None,
            host,
            shared: Arc::new(Shared {
                slots: Mutex::new(config.commands.iter().map(|_| Slot::default()).collect()),
            }),
            running: Running::default(),
            waker,
            next_look: active.then_some(now),
            next_run: config.commands.iter().map(|_| now).collect(),
            text: String::new(),
        };
        engine.look(now);
        engine.text = engine.render();
        engine
    }

    /// The text for the bar; empty when nothing is set.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The next moment the engine wants the loop to wake for: a look at the machine, or a command
    /// to start. Nothing when the text is empty.
    pub fn deadline(&self) -> Option<Instant> {
        let template = self.config.template.as_ref()?;
        let mut due = self.next_look;
        let slots = self.shared.slots.lock().ok()?;
        for (i, spec) in self.config.commands.iter().enumerate() {
            if template.commands().any(|n| n == spec.name)
                && !slots.get(i).is_some_and(|s| s.running)
            {
                let at = self.next_run[i];
                due = Some(due.map_or(at, |d| d.min(at)));
            }
        }
        due
    }

    /// Do what is due and take what the commands have said. True when the text changed.
    pub fn poll(&mut self, now: Instant) -> bool {
        if self.config.template.is_none() {
            return false;
        }
        let mut redraw = false;
        if self.next_look.is_some_and(|t| now >= t) {
            self.look(now);
            redraw = true;
        }
        self.start_commands(now);
        if let Ok(mut slots) = self.shared.slots.lock() {
            for slot in slots.iter_mut() {
                redraw |= std::mem::take(&mut slot.fresh);
            }
        }
        if !redraw {
            return false;
        }
        let text = self.render();
        std::mem::replace(&mut self.text, text) != self.text
    }

    /// Look at the machine for the fields the text uses, and set the time of the next look.
    fn look(&mut self, now: Instant) {
        let Some(template) = &self.config.template else {
            return;
        };
        let mut next = self.config.interval;
        if template.uses(Plain::Cpu) {
            self.cpu_value = self.cpu.sample();
            // The first figure needs a second look: it comes at the shortest interval.
            if self.cpu_value.is_none() {
                next = next.min(MIN_INTERVAL);
            }
        }
        self.next_look = Some(now + next);
    }

    fn start_commands(&mut self, now: Instant) {
        let Some(template) = &self.config.template else {
            return;
        };
        for (i, spec) in self.config.commands.iter().enumerate() {
            if !template.commands().any(|n| n == spec.name) || now < self.next_run[i] {
                continue;
            }
            {
                let Ok(mut slots) = self.shared.slots.lock() else {
                    return;
                };
                let Some(slot) = slots.get_mut(i) else {
                    continue;
                };
                // Never twice at once: a command that is still running is left alone.
                if slot.running {
                    continue;
                }
                slot.running = true;
            }
            self.next_run[i] = now + spec.interval;
            let (spec, shared, waker, running) = (
                spec.clone(),
                self.shared.clone(),
                self.waker.clone(),
                self.running.clone(),
            );
            let spawned = std::thread::Builder::new()
                .name("arcade-status-command".to_string())
                .spawn(move || {
                    let value = run_command(&spec.run, spec.timeout, &running);
                    if let Ok(mut slots) = shared.slots.lock()
                        && let Some(slot) = slots.get_mut(i)
                    {
                        if let Some(value) = value {
                            slot.fresh |= slot.value != value;
                            slot.value = value;
                        }
                        slot.running = false;
                    }
                    if let Some(waker) = waker {
                        let _ = waker.wake();
                    }
                });
            if spawned.is_err()
                && let Ok(mut slots) = self.shared.slots.lock()
                && let Some(slot) = slots.get_mut(i)
            {
                slot.running = false;
            }
        }
    }

    fn render(&self) -> String {
        let Some(template) = &self.config.template else {
            return String::new();
        };
        let slots = self.shared.slots.lock();
        let mut out = String::new();
        for part in &template.parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Field(Plain::Cpu) => out.push_str(&percent(self.cpu_value)),
                Part::Field(Plain::Memory) => out.push_str(&percent(sysstat::memory_percent())),
                Part::Field(Plain::Load) => match sysstat::load_average() {
                    Some(l) => out.push_str(&format!("{l:.2}")),
                    None => out.push_str("--"),
                },
                Part::Field(Plain::Time) => {
                    out.push_str(&sysstat::format_time(&self.config.time_format));
                }
                Part::Field(Plain::Host) => out.push_str(&self.host),
                Part::Command(name) => {
                    let at = self.config.commands.iter().position(|c| &c.name == name);
                    if let (Some(at), Ok(slots)) = (at, &slots)
                        && let Some(slot) = slots.get(at)
                    {
                        out.push_str(&slot.value);
                    }
                }
            }
        }
        out.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_TEXT)
            .collect()
    }
}

fn percent(value: Option<f64>) -> String {
    match value {
        Some(p) => format!("{:.0}%", p.clamp(0.0, 100.0)),
        None => "--%".to_string(),
    }
}

/// Run a command and return the first line it printed, or nothing when it printed none in time
/// (it is then killed, with everything it started) or could not run. The output is read while
/// the command runs, up to the end of the first line or `MAX_OUTPUT` bytes, so a command that
/// prints a lot is never stuck on a full pipe, and what it left running in the background does
/// not keep the answer waiting. The command and what it started are killed when the answer is
/// in.
fn run_command(run: &str, timeout: Duration, running: &Running) -> Option<String> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(run)
        .current_dir(Path::new("/"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let pid = child.id();
    if let Ok(mut r) = running.lock() {
        r.push(pid);
    }
    let mut stdout = child.stdout.take()?;
    let (done, answer) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("arcade-status-read".to_string())
        .spawn(move || {
            let mut bytes = Vec::new();
            let mut buf = [0u8; 512];
            while bytes.len() < MAX_OUTPUT && !bytes.contains(&b'\n') {
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => bytes.extend_from_slice(&buf[..n.min(MAX_OUTPUT - bytes.len())]),
                }
            }
            let _ = done.send(bytes);
        });
    let bytes = match reader {
        Ok(_) => answer.recv_timeout(timeout).ok(),
        Err(_) => None,
    };
    // SAFETY: signalling the command's own process group, which has not been waited for.
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
    let _ = child.wait();
    if let Ok(mut r) = running.lock() {
        r.retain(|p| *p != pid);
    }
    let bytes = bytes?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.lines().next().unwrap_or("").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(right: &str, commands: Vec<CommandSpec>) -> RightConfig {
        RightConfig {
            template: Some(Template::parse(right).unwrap()),
            commands,
            ..RightConfig::default()
        }
    }

    #[test]
    fn a_template_reads_its_fields_and_refuses_what_is_not_one() {
        let t = Template::parse("{cpu} {memory}|{{x}} {command:git}").unwrap();
        assert!(t.uses(Plain::Cpu) && t.uses(Plain::Memory) && !t.uses(Plain::Load));
        assert_eq!(t.commands().collect::<Vec<_>>(), ["git"]);
        for bad in ["{nope}", "{cpu", "cpu}", "{command:}", "{command}"] {
            assert!(Template::parse(bad).is_err(), "{bad}");
        }
        assert!(Template::parse("{nope}").unwrap_err().contains("{nope}"));
    }

    #[test]
    fn times_are_written_in_seconds_minutes_or_hours() {
        assert_eq!(parse_duration("5s"), Ok(Duration::from_secs(5)));
        assert_eq!(parse_duration("2m"), Ok(Duration::from_secs(120)));
        assert_eq!(parse_duration("1h"), Ok(Duration::from_secs(3600)));
        assert_eq!(parse_duration("7"), Ok(Duration::from_secs(7)));
        for bad in ["", "s", "5x", "-1s", "1.5s", "99999999999999999999s"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn nothing_is_set_nothing_is_due_and_no_text_is_made() {
        let mut engine = Engine::new(&RightConfig::default(), None);
        assert_eq!(engine.text(), "");
        assert_eq!(engine.deadline(), None);
        assert!(!engine.poll(Instant::now() + Duration::from_secs(60)));
    }

    #[test]
    fn only_the_fields_the_text_uses_are_looked_at_and_the_next_look_is_one_interval_away() {
        let mut engine = Engine::new(&config("{host}", Vec::new()), None);
        assert!(!engine.text().is_empty());
        let due = engine.deadline().expect("a look is due");
        let wait = due.saturating_duration_since(Instant::now());
        assert!(
            wait <= DEFAULT_INTERVAL && wait > Duration::from_secs(4),
            "{wait:?}"
        );
        // Without cpu in the text the processors are never sampled.
        assert_eq!(engine.cpu_value, None);
        engine.poll(due);
        assert_eq!(engine.cpu_value, None);
        assert!(!engine.cpu.looked());
    }

    #[test]
    fn a_cpu_field_has_no_figure_until_the_second_look_which_comes_at_the_shortest_interval() {
        let engine = Engine::new(&config("{cpu}", Vec::new()), None);
        assert_eq!(engine.text(), "--%");
        let wait = engine
            .deadline()
            .unwrap()
            .saturating_duration_since(Instant::now());
        assert!(wait <= MIN_INTERVAL, "{wait:?}");
    }

    fn spec(run: &str, interval: u64, timeout_ms: u64) -> CommandSpec {
        CommandSpec {
            name: "c".to_string(),
            run: run.to_string(),
            interval: Duration::from_secs(interval),
            timeout: Duration::from_millis(timeout_ms),
        }
    }

    fn wait_for(engine: &mut Engine, what: &str, done: impl Fn(&Engine) -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while !done(engine) {
            assert!(Instant::now() < until, "never: {what}");
            std::thread::sleep(Duration::from_millis(20));
            engine.poll(Instant::now());
        }
    }

    #[test]
    fn a_command_gives_its_first_line_and_a_command_that_is_too_slow_is_killed_and_keeps_the_old_value()
     {
        let dir = std::env::temp_dir().join(format!("arcade-statusright-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let flag = dir.join("slow");
        let run = format!(
            "if [ -e {f} ]; then sleep 30; else echo 'first line'; echo second; fi",
            f = flag.display()
        );
        let mut engine = Engine::new(&config("[{command:c}]", vec![spec(&run, 1, 300)]), None);
        engine.poll(Instant::now());
        wait_for(&mut engine, "the value", |e| e.text() == "[first line]");
        // The next run is slow: it is killed after the time limit; the value stays.
        std::fs::write(&flag, "").unwrap();
        let slow_started = Instant::now();
        std::thread::sleep(Duration::from_millis(1100));
        engine.poll(Instant::now());
        wait_for(&mut engine, "the slow run to end", |e| {
            e.shared.slots.lock().unwrap()[0].running.eq(&false)
        });
        assert!(slow_started.elapsed() < Duration::from_secs(10));
        assert_eq!(engine.text(), "[first line]");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_command_is_never_started_while_it_still_runs() {
        let dir =
            std::env::temp_dir().join(format!("arcade-statusright-once-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("starts");
        let run = format!("echo x >> {}; sleep 2; echo done", log.display());
        let mut engine = Engine::new(&config("{command:c}", vec![spec(&run, 1, 10_000)]), None);
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(1800) {
            engine.poll(Instant::now());
            std::thread::sleep(Duration::from_millis(50));
        }
        let starts = std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(
            starts, 1,
            "one run took two seconds and the interval is one"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_command_that_prints_a_lot_still_gives_its_first_line() {
        let started = Instant::now();
        let got = run_command(
            "echo first; yes | head -c 300000",
            Duration::from_secs(5),
            &Running::default(),
        );
        assert_eq!(got.as_deref(), Some("first"));
        assert!(started.elapsed() < Duration::from_secs(4));
        let got = run_command(
            "yes | head -c 300000",
            Duration::from_secs(5),
            &Running::default(),
        );
        assert_eq!(got.as_deref(), Some("y"));
    }

    #[test]
    fn a_child_left_running_in_the_background_does_not_hold_the_answer_past_the_limit() {
        let started = Instant::now();
        let got = run_command(
            "(sleep 6 &); echo hi",
            Duration::from_secs(1),
            &Running::default(),
        );
        let took = started.elapsed();
        assert_eq!(got.as_deref(), Some("hi"));
        assert!(took < Duration::from_millis(1500), "{took:?}");
    }

    #[test]
    fn a_command_that_prints_no_line_end_gives_at_most_the_size_limit() {
        let got = run_command(
            "head -c 20000 /dev/zero | tr '\\0' 'a'",
            Duration::from_secs(5),
            &Running::default(),
        );
        assert_eq!(got.map(|g| g.len()), Some(MAX_OUTPUT));
    }
}
