//! What the tests of the pane commands share. The environment of every command is cleared first:
//! nothing of the machine's own Arcade reaches these.

#![allow(dead_code)]

use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT};

pub const ARCADE: &str = env!("CARGO_BIN_EXE_arcade");

pub fn command(socket: &Path, pane: Option<u64>, args: &[&str]) -> Command {
    let mut command = Command::new(ARCADE);
    command
        .args(args)
        .env_clear()
        .env("ARCADE_SOCKET", socket)
        .env("HOME", "/nonexistent")
        .stdin(Stdio::null());
    if let Some(pane) = pane {
        command.env("ARCADE_PANE", pane.to_string());
        command.env("ARCADE", socket);
    }
    command
}

/// Run `arcade` with no terminal, as a script would, and wait for it to end.
pub fn run(daemon: &TestDaemon, pane: Option<u64>, args: &[&str]) -> Output {
    command(daemon.socket(), pane, args)
        .output()
        .expect("run arcade")
}

pub fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

pub fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

pub fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// One row of `list-panes`.
#[derive(Debug, Clone)]
pub struct PaneRow {
    pub id: u64,
    pub session: String,
    pub window: String,
    pub window_name: String,
    pub position: usize,
    pub size: String,
    pub title: String,
    pub program: String,
    pub focus: bool,
    /// What the last column says: `dead:<code>` and `popup`, as words.
    pub state: String,
}

pub fn panes(daemon: &TestDaemon) -> Vec<PaneRow> {
    let o = run(daemon, None, &["list-panes"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    out(&o)
        .lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            assert_eq!(f.len(), 10, "{line:?}");
            PaneRow {
                id: f[0].parse().unwrap(),
                session: f[1].to_string(),
                window: f[2].to_string(),
                window_name: f[3].to_string(),
                position: f[4].parse().unwrap(),
                size: f[5].to_string(),
                title: f[6].to_string(),
                program: f[7].to_string(),
                focus: f[8] == "*",
                state: f[9].to_string(),
            }
        })
        .collect()
}

/// A session whose only pane runs `script` under `sh -c`, with an attached client.
pub fn session_running(daemon: &TestDaemon, name: &str, script: &str) -> (TestClient, u64) {
    let client = daemon
        .attach(
            AttachOptions::new()
                .size(100, 30)
                .named(name)
                .command(&["sh", "-c", script]),
        )
        .expect("attach");
    let id = panes(daemon)
        .into_iter()
        .find(|p| p.session == name)
        .expect("the pane of the session")
        .id;
    (client, id)
}

/// Run `capture-pane` until its output satisfies `done` (a program in a pane needs time to
/// print), and return the last output.
pub fn capture_until(
    daemon: &TestDaemon,
    pane: &str,
    extra: &[&str],
    done: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + WAIT;
    loop {
        let mut args = vec!["capture-pane", "-p", "-t", pane];
        args.extend_from_slice(extra);
        let o = run(daemon, None, &args);
        let text = out(&o);
        if code(&o) == 0 && done(&text) {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "capture-pane of {pane} {extra:?} never satisfied the check; last output (exit {}):\n{text}\n{}",
            code(&o),
            err(&o)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn spawn(daemon: &TestDaemon, pane: Option<u64>, args: &[&str]) -> Child {
    command(daemon.socket(), pane, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start arcade")
}

/// A pane that runs the program that answers questions (`arcade_testkit::ASK_PROGRAM`), waiting
/// for a question. Returns the client that is attached, and the pane.
pub fn asking_session(daemon: &TestDaemon, name: &str) -> (TestClient, u64) {
    let program = arcade_testkit::write_ask_program(daemon.dir());
    let client = daemon
        .attach(
            AttachOptions::new()
                .size(100, 30)
                .named(name)
                .command(&["perl", program.to_str().unwrap()]),
        )
        .expect("attach");
    let pane = panes(daemon)
        .into_iter()
        .find(|p| p.session == name)
        .expect("the pane")
        .id;
    capture_until(daemon, &pane.to_string(), &[], |t| t.contains("ready"));
    (client, pane)
}

/// A shell in a pane that runs `setup` and then prints `ready` on a line of its own, and what
/// it prints after that. Returns the client and the pane.
pub fn shell_running(daemon: &TestDaemon, name: &str, setup: &str) -> (TestClient, u64) {
    let mut client = daemon
        .attach(AttachOptions::new().size(100, 30).named(name))
        .expect("attach");
    client.wait_for_prompt().unwrap();
    client.type_line(&format!("{setup}; echo re''ady"));
    let pane = panes(daemon)
        .into_iter()
        .find(|p| p.session == name)
        .expect("the pane")
        .id;
    capture_until(daemon, &pane.to_string(), &[], |t| {
        t.lines().any(|l| l == "ready")
    });
    (client, pane)
}

/// A program that prints the hexadecimal of every byte it is sent, in raw mode, after `setup`
/// (what it asks of the terminal). The bytes printed so far come from `hex_seen`.
pub fn hex_pane(daemon: &TestDaemon, name: &str, setup: &str) -> (TestClient, u64) {
    let script = daemon.dir().join(format!("hex-{name}.pl"));
    std::fs::write(
        &script,
        "$|=1; binmode STDIN; print \"HEXSTART\\r\\n\"; while(sysread(STDIN,$b,1)){printf \"%02x \",ord($b)}",
    )
    .unwrap();
    let (client, pane) = session_running(
        daemon,
        name,
        &format!("stty raw -echo; {setup}; exec perl {}", script.display()),
    );
    capture_until(daemon, &pane.to_string(), &[], |t| t.contains("HEXSTART"));
    (client, pane)
}

/// The bytes a program started by [`hex_pane`] has seen, as `hex hex hex`.
pub fn hex_seen(daemon: &TestDaemon, pane: u64) -> String {
    let text = out(&run(
        daemon,
        None,
        &["capture-pane", "-p", "-J", "-t", &pane.to_string()],
    ));
    let after: Vec<&str> = text
        .lines()
        .skip_while(|l| *l != "HEXSTART")
        .skip(1)
        .collect();
    after
        .join(" ")
        .split_whitespace()
        .filter(|w| w.len() == 2 && w.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Wait until the bytes seen are `expected`.
pub fn expect_hex(daemon: &TestDaemon, pane: u64, expected: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let seen = hex_seen(daemon, pane);
        if seen == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the program saw `{seen}`, expected `{expected}`"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A command that runs in the background: its answers are read as they come.
pub struct Background {
    child: Child,
    stdout: std::sync::mpsc::Receiver<String>,
    stderr: std::sync::mpsc::Receiver<String>,
}

pub fn background(daemon: &TestDaemon, pane: Option<u64>, args: &[&str]) -> Background {
    let mut child = spawn(daemon, pane, args);
    let (out_tx, stdout) = std::sync::mpsc::channel();
    let (err_tx, stderr) = std::sync::mpsc::channel();
    let child_out = child.stdout.take().unwrap();
    let child_err = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in
            std::io::BufRead::lines(std::io::BufReader::new(child_out)).map_while(Result::ok)
        {
            if out_tx.send(line).is_err() {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        for line in
            std::io::BufRead::lines(std::io::BufReader::new(child_err)).map_while(Result::ok)
        {
            if err_tx.send(line).is_err() {
                break;
            }
        }
    });
    Background {
        child,
        stdout,
        stderr,
    }
}

impl Background {
    /// Wait for the line `ready` on the error output (the command was given `--ready`).
    pub fn wait_ready(&self) {
        let line = self
            .stderr
            .recv_timeout(WAIT)
            .expect("the command said nothing");
        assert_eq!(line, "ready", "first thing on the error output");
    }

    /// The next line of the standard output.
    pub fn line(&self) -> Option<String> {
        self.stdout.recv_timeout(WAIT).ok()
    }

    /// The next line of the standard output, if one comes within `within`.
    pub fn line_within(&self, within: Duration) -> Option<String> {
        self.stdout.recv_timeout(within).ok()
    }

    /// Whether the command has ended already.
    pub fn ended(&mut self) -> Option<i32> {
        self.child
            .try_wait()
            .ok()
            .flatten()
            .map(|s| s.code().unwrap_or(-1))
    }

    /// Wait for the command to end: its exit code, the rest of the standard output, and the
    /// error output.
    pub fn finish(mut self) -> (i32, Vec<String>, Vec<String>) {
        let deadline = Instant::now() + WAIT;
        let code = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status.code().unwrap_or(-1);
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                panic!("the command did not end");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        std::thread::sleep(Duration::from_millis(20));
        (
            code,
            self.stdout.try_iter().collect(),
            self.stderr.try_iter().collect(),
        )
    }

    pub fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// End it as a person does with Ctrl+C.
    pub fn interrupt(mut self) {
        // SAFETY: kill with plain integers, on a child of this process.
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGINT);
        }
        let _ = self.child.wait();
    }
}

/// Wait until the daemon holds no wait at all, and no pattern in a pane.
pub fn expect_no_waits(daemon: &TestDaemon) {
    let deadline = Instant::now() + WAIT;
    loop {
        let (_, status) = daemon.command("server.waits", &[]).unwrap();
        if status == "waits 0 channel-waits 0 channels 0 taps 0" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the daemon still holds: {status}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Wait until `count` commands wait on channels.
pub fn expect_channel_waits(daemon: &TestDaemon, count: usize) {
    let deadline = Instant::now() + WAIT;
    loop {
        let (_, status) = daemon.command("server.waits", &[]).unwrap();
        if status.contains(&format!("channel-waits {count} ")) {
            return;
        }
        assert!(Instant::now() < deadline, "the daemon holds: {status}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A session that only keeps the daemon alive while the pane under test comes and goes.
pub fn keeper(daemon: &TestDaemon) -> TestClient {
    session_running(daemon, "keeper", "sleep 600").0
}
