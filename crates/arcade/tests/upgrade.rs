//! `arcade upgrade`: the daemon continues as another program in the same process and keeps its
//! sessions, the programs in the panes and the attached screens. These run the real `arcade`
//! (a copy of it plays the new program) on a private socket in a private directory.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use arcade_proto::{DetachReason, ServerMessage};
use arcade_testkit::{AttachOptions, PtyHost, Screened, TestClient, WAIT};

const ARCADE: &str = env!("CARGO_BIN_EXE_arcade");

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct Env {
    dir: PathBuf,
    socket: PathBuf,
}

impl Env {
    fn new() -> Env {
        let dir = PathBuf::from(format!(
            "/tmp/arc-up-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(dir.join(".config/arcade")).unwrap();
        let bin_dir = Path::new(ARCADE).parent().unwrap().display().to_string();
        std::fs::write(
            dir.join(".profile"),
            format!("PS1='$ '\nPATH={bin_dir}:$PATH\nexport PATH\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join(".config/arcade/config.toml"),
            "[power]\nprevent-sleep = false\n",
        )
        .unwrap();
        let socket = dir.join("s");
        Env { dir, socket }
    }

    fn env(&self) -> Vec<String> {
        let bin_dir = Path::new(ARCADE).parent().unwrap().display().to_string();
        vec![
            format!("PATH={bin_dir}:/usr/bin:/bin:/usr/sbin:/sbin"),
            format!("HOME={}", self.dir.display()),
            "PS1=$ ".to_string(),
            "LANG=en_US.UTF-8".to_string(),
            "SHELL=/bin/sh".to_string(),
            "TERM=xterm-256color".to_string(),
            format!("ARCADE_SOCKET={}", self.socket.display()),
        ]
    }

    fn host(&self, program: &Path, args: &[&str]) -> PtyHost {
        PtyHost::spawn(program, args, self.env(), &self.dir, 80, 24)
    }

    fn host_with(&self, program: &Path, args: &[&str], extra: &[&str]) -> PtyHost {
        let mut env = self.env();
        env.extend(extra.iter().map(|e| e.to_string()));
        PtyHost::spawn(program, args, env, &self.dir, 80, 24)
    }

    /// Run a command with no terminal and extra environment (a test version, for one).
    fn plain_env(&self, program: &Path, args: &[&str], extra: &[&str]) -> Output {
        let mut command = Command::new(program);
        command.args(args).env_clear().stdin(Stdio::null());
        for entry in self
            .env()
            .iter()
            .map(String::as_str)
            .chain(extra.iter().copied())
        {
            let (k, v) = entry.split_once('=').unwrap();
            command.env(k, v);
        }
        command.output().expect("run arcade")
    }

    fn set_config(&self, text: &str) {
        std::fs::write(
            self.dir.join(".config/arcade/config.toml"),
            format!("[power]\nprevent-sleep = false\n{text}"),
        )
        .unwrap();
    }

    fn replaced(&self) -> bool {
        self.log().contains("daemon replaced its program")
    }

    fn plain_with(&self, program: &Path, args: &[&str]) -> Output {
        let mut command = Command::new(program);
        command.args(args).env_clear().stdin(Stdio::null());
        for entry in self.env() {
            let (k, v) = entry.split_once('=').unwrap();
            command.env(k, v);
        }
        command.output().expect("run arcade")
    }

    fn plain(&self, args: &[&str]) -> Output {
        self.plain_with(Path::new(ARCADE), args)
    }

    /// A copy of the program under test: the "new" program of an upgrade.
    fn copy_of_program(&self, name: &str) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::copy(ARCADE, &path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn upgrade_to(&self, program: &Path) -> Output {
        self.plain(&["upgrade", "--force", program.to_str().unwrap()])
    }

    fn sessions(&self) -> String {
        String::from_utf8_lossy(&self.plain(&["ls"]).stdout).to_string()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.socket.with_extension("log")).unwrap_or_default()
    }

    /// The process number the daemon says it runs as, each time it says so.
    fn daemon_pids(&self) -> Vec<u32> {
        self.log()
            .lines()
            .filter(|l| l.contains("daemon "))
            .filter_map(|l| {
                let at = l.find("process ")?;
                l[at + 8..]
                    .split(|c: char| !c.is_ascii_digit())
                    .next()?
                    .parse()
                    .ok()
            })
            .collect()
    }

    fn client(&self, session: &str, cols: u16, rows: u16) -> TestClient {
        let mut options = AttachOptions::new()
            .existing(Some(session))
            .size(cols, rows);
        options.cwd = Some(self.dir.display().to_string());
        options.env = Some(self.env());
        TestClient::attach_to(&self.socket, options).expect("attach")
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = self.plain(&["kill-server"]);
        let start = Instant::now();
        while self.socket.exists() && start.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// Type a line until a row starting with `prefix` shows: keys typed in the moment between the old
/// screen leaving and the new one attaching are lost, as they are for a person.
fn type_until_row_starting(host: &mut PtyHost, line: &str, prefix: &str) {
    for _ in 0..6 {
        host.type_line(line);
        if host.wait_until(Duration::from_secs(2), |h| {
            h.screen_text()
                .lines()
                .any(|l| l.trim_start_matches('│').starts_with(prefix))
        }) {
            return;
        }
    }
    panic!("no row starts with {prefix:?}:\n{}", host.screen_text());
}

/// Wait until a row of the screen starts with `prefix` (a row is matched whole by `wait_for_row`);
/// the side of a zoom's frame before it does not count.
fn wait_for_row_starting(host: &mut PtyHost, prefix: &str) {
    let found = host.wait_until(WAIT, |h| {
        h.screen_text()
            .lines()
            .any(|l| l.trim_start_matches('│').starts_with(prefix))
    });
    assert!(
        found,
        "no row starts with {prefix:?}:\n{}",
        host.screen_text()
    );
}

/// What a person sees: a shell in a session; the daemon continues as the new program; the
/// screen comes back by itself in the same terminal with the same shell, and what was typed
/// before is still there.
#[test]
fn an_upgrade_keeps_the_shell_and_the_screen_comes_back_by_itself() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    let mut host = env.host(Path::new(ARCADE), &["new", "-s", "main"]);
    host.wait_for_prompt().unwrap();
    host.type_line("echo shell-$$");
    wait_for_row_starting(&mut host, "shell-");
    let before = host.screen_text();
    let pid_before: String = before
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("shell-").map(str::to_string))
        .filter(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty())
        .expect("the shell's number");
    let pids = env.daemon_pids();

    let out = env.upgrade_to(&new);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("upgraded"), "{}", text(&out));
    // An upgrade that really went ahead says so, before its result.
    assert!(text(&out).starts_with("upgrading to "), "{}", text(&out));

    // The same terminal shows the session again, with what it showed, and the shell answers.
    type_until_row_starting(&mut host, "echo again-$$", "again-");
    let after = host.screen_text();
    assert!(after.contains(&format!("shell-{pid_before}")), "{after}");
    assert!(after.contains(&format!("again-{pid_before}")), "{after}");

    // One session still, one daemon process throughout, which now runs the new program.
    assert!(env.sessions().contains("main"), "{}", env.sessions());
    let after_pids = env.daemon_pids();
    assert!(after_pids.len() > pids.len(), "{:?}", env.log());
    assert!(
        after_pids.iter().all(|p| *p == pids[0]),
        "the daemon's process changed: {after_pids:?}"
    );
    assert!(env.log().contains("daemon replaced its program"));
    // The saved copy of the old program is gone once the new one is ready.
    let leftovers: Vec<_> = std::fs::read_dir(&env.dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("arcade-previous")
        })
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// A client that does not know how to start the new program is told, and the session is there
/// for the next attach.
#[test]
fn an_attached_client_is_told_which_program_and_session_to_attach_again() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "work", "/bin/sh"])
            .status
            .success()
    );
    let mut client = env.client("work", 100, 30);
    client.wait_for_prompt().unwrap();
    let out = env.upgrade_to(&new);
    assert!(out.status.success(), "{}", text(&out));
    let told = client.wait_until(WAIT, |c| {
        c.messages.iter().any(|m| {
            matches!(
                m,
                ServerMessage::Detached {
                    reason: DetachReason::Upgraded,
                    ..
                }
            )
        })
    });
    assert!(told, "{:?}", client.messages.last());
    let message = client
        .messages
        .iter()
        .find_map(|m| match m {
            ServerMessage::Detached {
                reason: DetachReason::Upgraded,
                message,
            } => Some(message.clone()),
            _ => None,
        })
        .unwrap();
    let (program, session) = message.split_once('\0').expect("program and session");
    assert_eq!(session, "work");
    assert!(program.ends_with("arcade-new"), "{program}");
    // Attaching again, as the client does, finds the shell where it was.
    let mut again = env.client("work", 100, 30);
    again.type_line("echo back");
    again.wait_for_text("back").unwrap();
}

impl Env {
    /// Start a daemon from a copy of the program with one session, and a client in it that has
    /// typed `echo pid-$$`; returns the copy, the client and the shell's number.
    fn running_from_a_copy(&self) -> (PathBuf, TestClient, String) {
        let live = self.copy_of_program("arcade-live");
        assert!(
            self.plain_with(&live, &["new", "-d", "-s", "work", "/bin/sh"])
                .status
                .success()
        );
        let mut client = self.client("work", 100, 30);
        client.type_line("echo pid-$$");
        let number = wait_for_number(&mut client, "pid-");
        (live, client, number)
    }

    /// Another build of the same version, installed over `live`: a new file with other bytes is
    /// moved onto the path, as an install does.
    fn install_another_build_over(&self, live: &Path) {
        let next = self.dir.join("arcade-live.next");
        let mut bytes = std::fs::read(ARCADE).unwrap();
        bytes.extend_from_slice(b"\0another build of the same version");
        std::fs::write(&next, bytes).unwrap();
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(&next, live).unwrap();
    }
}

/// The digits after `prefix` on a row of the client's screen, once there are some.
fn wait_for_number(client: &mut TestClient, prefix: &str) -> String {
    let mut found = None;
    let ok = client.wait_until(WAIT, |c| {
        found = c.screen_rows().iter().find_map(|r| {
            let digits: String = r
                .strip_prefix(prefix)?
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            (!digits.is_empty()).then_some(digits)
        });
        found.is_some()
    });
    assert!(ok, "no {prefix}<number> row:\n{}", client.screen_text());
    found.unwrap()
}

/// Installs between releases keep the path and the version number while the program changes: the
/// daemon compares the bytes, so another build is upgraded to without `--force`, says so, and the
/// pane's program keeps running.
#[test]
fn another_build_at_the_same_path_and_version_upgrades_without_force() {
    let env = Env::new();
    let (live, client, number) = env.running_from_a_copy();
    drop(client);
    env.install_another_build_over(&live);
    let out = env.plain_with(&live, &["upgrade"]);
    assert!(out.status.success(), "{}", text(&out));
    let line = text(&out);
    assert!(line.contains("upgraded"), "{line}");
    assert!(line.contains("(different build)"), "{line}");
    assert!(!line.contains("nothing to upgrade"), "{line}");
    let mut again = env.client("work", 100, 30);
    again.type_line("echo again-$$");
    assert_eq!(wait_for_number(&mut again, "again-"), number);
}

/// The same build, run again, is still told there is nothing to do.
#[test]
fn the_same_build_still_has_nothing_to_upgrade() {
    let env = Env::new();
    let (live, _client, _) = env.running_from_a_copy();
    let out = env.plain_with(&live, &["upgrade"]);
    assert!(!out.status.success());
    assert!(text(&out).contains("nothing to upgrade"), "{}", text(&out));
    assert!(!text(&out).contains("upgrading to"), "{}", text(&out));
}

/// A daemon from before the bytes were compared answers by place and version only. It cannot say
/// which build it runs, so a file written after it started is taken as another build, and one
/// that is older than the daemon keeps the old answer.
#[test]
fn a_daemon_that_cannot_say_which_build_it_runs_is_judged_by_the_file_date() {
    let env = Env::new();
    let (live, client, number) = env.running_from_a_copy();
    drop(client);
    let play_old_daemon =
        || std::fs::write(env.socket.with_extension("fault"), "old-refusal").unwrap();
    // The file is older than the daemon: the old answer stands.
    play_old_daemon();
    let out = env.plain_with(&live, &["upgrade"]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("is this program and version"),
        "{}",
        text(&out)
    );
    // Written after the daemon started: it is upgraded to, without `--force`.
    std::thread::sleep(Duration::from_millis(50));
    env.install_another_build_over(&live);
    play_old_daemon();
    let out = env.plain_with(&live, &["upgrade"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("upgraded"), "{}", text(&out));
    let mut again = env.client("work", 100, 30);
    again.type_line("echo again-$$");
    assert_eq!(wait_for_number(&mut again, "again-"), number);
}

/// What the new program refuses or fails at, before and after the point of no return, never
/// costs a session.
#[test]
fn refusals_change_nothing() {
    let env = Env::new();
    assert!(
        env.plain(&["new", "-d", "-s", "keep", "/bin/sh"])
            .status
            .success()
    );
    // The same program and version: nothing to do, unless forced.
    let out = env.plain(&["upgrade", ARCADE]);
    assert!(!out.status.success());
    assert!(text(&out).contains("nothing to upgrade"), "{}", text(&out));
    // Nothing started, so nothing says that an upgrade is under way.
    assert!(!text(&out).contains("upgrading to"), "{}", text(&out));
    // A file that is not a program.
    let junk = env.dir.join("junk");
    std::fs::write(&junk, "not a program").unwrap();
    std::fs::set_permissions(&junk, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = env.plain(&["upgrade", "--force", junk.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(text(&out).contains("cannot take over"), "{}", text(&out));
    // A program anybody can write to is not trusted.
    let open = env.copy_of_program("arcade-open");
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
    let out = env.plain(&["upgrade", "--force", open.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(text(&out).contains("written by others"), "{}", text(&out));
    // A rehearsal that fails.
    let new = env.copy_of_program("arcade-new");
    std::fs::write(env.socket.with_extension("fault"), "rehearsal-error").unwrap();
    let out = env.upgrade_to(&new);
    assert!(!out.status.success());
    assert!(text(&out).contains("cannot take over"), "{}", text(&out));
    assert!(env.sessions().contains("keep"), "{}", env.sessions());
    assert!(env.log().lines().filter(|l| l.contains("started")).count() == 1);
}

/// A new program that fails after the exec — by an error, a panic, a crash or by never saying
/// it is ready — is replaced by the old one, which restores the sessions and says so.
#[test]
fn a_new_program_that_fails_to_come_up_leaves_everything_on_the_old_one() {
    for fault in ["error", "panic", "crash", "hang"] {
        let env = Env::new();
        let new = env.copy_of_program("arcade-new");
        let mut host = env.host(Path::new(ARCADE), &["new", "-s", "main"]);
        host.wait_for_prompt().unwrap();
        host.type_line("echo shell-$$");
        wait_for_row_starting(&mut host, "shell-");
        std::fs::write(env.socket.with_extension("fault"), fault).unwrap();
        let out = env.upgrade_to(&new);
        assert!(!out.status.success(), "{fault}: {}", text(&out));
        assert!(
            text(&out).contains("the upgrade was undone"),
            "{fault}: {}",
            text(&out)
        );
        // The attached screen never left; the shell is the same one.
        type_until_row_starting(&mut host, "echo still-$$", "still-");
        let screen = host.screen_text();
        assert!(screen.contains("shell-"), "{fault}: {screen}");
        assert!(env.sessions().contains("main"), "{fault}");
        assert!(env.log().contains("undone"), "{fault}: {}", env.log());
        let leftovers = std::fs::read_dir(&env.dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("arcade-previous")
            })
            .count();
        assert_eq!(leftovers, 0, "{fault}");
        // And the daemon can still be upgraded afterwards.
        let out = env.upgrade_to(&new);
        assert!(out.status.success(), "{fault}: {}", text(&out));
    }
}

/// A pane with a fast writer loses nothing and repeats nothing across an upgrade.
#[test]
fn a_counting_loop_is_neither_cut_nor_repeated() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    let script = "i=0; while [ $i -lt 1500 ]; do echo n$i; i=$((i+1)); sleep 0.002; done; echo finished; sleep 1000";
    assert!(
        env.plain(&["new", "-d", "-s", "count", "/bin/sh", "-c", script])
            .status
            .success()
    );
    let mut client = env.client("count", 100, 30);
    client.wait_for_text("n300").unwrap();
    let out = env.upgrade_to(&new);
    assert!(out.status.success(), "{}", text(&out));
    // The whole history on one screen: every number once, in order.
    let mut all = env.client("count", 100, 2200);
    all.wait_for_text_within("finished", Duration::from_secs(60))
        .unwrap();
    let rows = all.screen_rows();
    let numbers: Vec<u32> = rows
        .iter()
        .filter_map(|r| r.trim().strip_prefix('n')?.parse().ok())
        .collect();
    let expected: Vec<u32> = (0..1500).collect();
    assert_eq!(numbers.len(), expected.len(), "{} numbers", numbers.len());
    assert_eq!(numbers, expected);
}

/// A program that ends while the daemon replaces itself is still reaped, and its pane closes.
#[test]
fn a_program_that_ends_during_upgrades_is_reaped_and_its_pane_closes() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "stay", "/bin/sh"])
            .status
            .success()
    );
    assert!(
        env.plain(&[
            "new",
            "-d",
            "-s",
            "short",
            "/bin/sh",
            "-c",
            "sleep 0.4; exit 0"
        ])
        .status
        .success()
    );
    let start = Instant::now();
    let mut upgrades = 0;
    while env.sessions().contains("short") && start.elapsed() < Duration::from_secs(10) {
        let out = env.upgrade_to(&new);
        assert!(out.status.success(), "{}", text(&out));
        upgrades += 1;
    }
    assert!(!env.sessions().contains("short"), "{}", env.sessions());
    assert!(env.sessions().contains("stay"));
    assert!(upgrades >= 1);
    // No process of ours is left as a zombie.
    let zombies = Command::new("ps")
        .args(["-axo", "stat=,command="])
        .output()
        .unwrap();
    let zombies = String::from_utf8_lossy(&zombies.stdout);
    assert!(
        !zombies
            .lines()
            .any(|l| l.trim_start().starts_with('Z') && l.contains("sleep 0.4")),
        "{zombies}"
    );
}

/// Makes the snapshot kept under `crates/daemon/tests/snapshots/`: a real daemon with two
/// windows, a split, history, links, a title, a progress report and a full-screen program. Run
/// by hand when a release changes the format:
/// `ARCADE_FIXTURE_OUT=<file> cargo test -p arcade --test upgrade -- --ignored write_the_snapshot`.
/// The snapshot holds the environment and directories the session was started with, so this one
/// starts from a directory and an environment that name nothing of the machine.
#[test]
#[ignore = "writes a file by hand"]
fn write_the_snapshot_fixture() {
    let out = std::env::var("ARCADE_FIXTURE_OUT").expect("ARCADE_FIXTURE_OUT names the file");
    let env = Env::new();
    let old = env.copy_of_program("arcade-old");
    let new = env.copy_of_program("arcade-new");
    let clean_env: Vec<String> = vec![
        "PATH=/usr/bin:/bin".to_string(),
        format!("HOME={}", env.dir.display()),
        "PS1=$ ".to_string(),
        "LANG=en_US.UTF-8".to_string(),
        "SHELL=/bin/sh".to_string(),
    ];
    let mut command = Command::new(&old);
    command
        .args([
            "--socket",
            env.socket.to_str().unwrap(),
            "new",
            "-d",
            "-s",
            "work",
            "/bin/sh",
        ])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null());
    for entry in &clean_env {
        let (k, v) = entry.split_once('=').unwrap();
        command.env(k, v);
    }
    assert!(command.output().unwrap().status.success());
    let mut client = env.client("work", 100, 30);
    client.wait_for_prompt().unwrap();
    for line in [
        "i=0; while [ $i -lt 150 ]; do printf '\\033[1;3%dmhistory line %d\\033[0m\\n' $((i%7)) $i; i=$((i+1)); done".to_string(),
        "printf '\\033]0;a title\\007\\033]8;;https://example.com\\033\\\\a link\\033]8;;\\033\\\\\\n'".to_string(),
        "printf '\\033]9;4;1;40\\007\\033[5 q'".to_string(),
    ] {
        client.type_line(&line);
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(env.plain(&["run", "pane.split-right"]).status.success());
    client.type_line("printf '\\033[?1049h\\033[2J\\033[3;3Hfull screen program'");
    client.wait_for_text("full screen program").unwrap();
    assert!(env.plain(&["run", "window.new"]).status.success());
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(env.socket.with_extension("fault"), "keep-snapshot").unwrap();
    let result = env.upgrade_to(&new);
    assert!(result.status.success(), "{}", text(&result));
    std::fs::copy(env.socket.with_extension("snapshot"), &out).unwrap();
}

/// A client that speaks another protocol version cannot attach, but can still ask the daemon to
/// continue as its program: the daemon becomes that program, so the two protocols need not agree
/// for anything but the first message. After it, that program's own client attaches.
#[test]
fn a_client_of_another_protocol_can_ask_for_the_upgrade() {
    use arcade_proto::{ClientMessage, Decoder, PROTOCOL_VERSION, encode};
    use std::io::{Read, Write};
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "old", "/bin/sh"])
            .status
            .success()
    );
    let mut stream = std::os::unix::net::UnixStream::connect(&env.socket).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let send = |stream: &mut std::os::unix::net::UnixStream, m: &ClientMessage| {
        let mut buf = Vec::new();
        encode(m, &mut buf).unwrap();
        stream.write_all(&buf).unwrap();
    };
    send(
        &mut stream,
        &ClientMessage::Hello {
            version: PROTOCOL_VERSION + 7,
        },
    );
    let mut decoder: Decoder<ServerMessage> = Decoder::new();
    let mut wait_for = |stream: &mut std::os::unix::net::UnixStream,
                        want: &dyn Fn(&ServerMessage) -> bool|
     -> ServerMessage {
        let mut buf = [0u8; 4096];
        loop {
            while let Some(m) = decoder.next_message().unwrap() {
                if want(&m) {
                    return m;
                }
            }
            let n = stream.read(&mut buf).expect("the daemon answers");
            assert!(n > 0, "the daemon closed the connection");
            decoder.push(&buf[..n]);
        }
    };
    wait_for(&mut stream, &|m| {
        matches!(m, ServerMessage::VersionMismatch { .. })
    });
    send(
        &mut stream,
        &ClientMessage::Command {
            name: "server.upgrade".to_string(),
            args: vec![new.display().to_string(), "--force".to_string()],
        },
    );
    let answer = wait_for(&mut stream, &|m| {
        matches!(m, ServerMessage::CommandResult { .. })
    });
    match answer {
        ServerMessage::CommandResult { ok, output } => {
            assert!(ok && output.contains("upgraded"), "{output}");
        }
        _ => unreachable!(),
    }
    let mut client = env.client("old", 100, 30);
    client.type_line("echo back-again");
    client.wait_for_text("back-again").unwrap();
    assert!(env.log().contains("daemon replaced its program"));
}

/// Installing a newer arcade and attaching is all it takes: the attach finds the daemon older than
/// itself, asks it to continue as this program, and attaches to the same session.
#[test]
fn attaching_with_a_newer_program_upgrades_the_daemon_first() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    // The daemon says it is 0.0.1; the program that attaches says 9.9.9.
    assert!(
        env.plain_env(
            Path::new(ARCADE),
            &["new", "-d", "-s", "main", "/bin/sh"],
            &["ARCADE_FAKE_VERSION=0.0.1"]
        )
        .status
        .success()
    );
    assert!(!env.replaced());
    let mut host = env.host_with(
        &new,
        &["attach", "-t", "main"],
        &["ARCADE_FAKE_VERSION=9.9.9"],
    );
    host.type_line("echo here-$$");
    type_until_row_starting(&mut host, "echo here-$$", "here-");
    assert!(env.replaced(), "{}", env.log());
    assert!(env.log().contains("upgrade to"), "{}", env.log());
}

#[test]
fn with_the_setting_off_the_attach_does_not_upgrade() {
    let env = Env::new();
    env.set_config("[upgrade]\nauto = false\n");
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain_env(
            Path::new(ARCADE),
            &["new", "-d", "-s", "main", "/bin/sh"],
            &["ARCADE_FAKE_VERSION=0.0.1"]
        )
        .status
        .success()
    );
    let mut host = env.host_with(
        &new,
        &["attach", "-t", "main"],
        &["ARCADE_FAKE_VERSION=9.9.9"],
    );
    type_until_row_starting(&mut host, "echo here-$$", "here-");
    assert!(!env.replaced(), "{}", env.log());
}

#[test]
fn the_same_version_does_nothing() {
    let env = Env::new();
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh"])
            .status
            .success()
    );
    let mut host = env.host(Path::new(ARCADE), &["attach", "-t", "main"]);
    type_until_row_starting(&mut host, "echo here-$$", "here-");
    assert!(!env.replaced());
    assert!(!env.log().contains("upgrade to"), "{}", env.log());
}

/// When the daemon cannot take the program over, the attach goes on to the old daemon, and the
/// same program is not tried again on every attach.
#[test]
fn a_failed_rehearsal_attaches_to_the_old_daemon_and_is_not_tried_again() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain_env(
            Path::new(ARCADE),
            &["new", "-d", "-s", "main", "/bin/sh"],
            &["ARCADE_FAKE_VERSION=0.0.1"]
        )
        .status
        .success()
    );
    // The rehearsal fails once (the file is used up by it); a second try would work.
    std::fs::write(env.socket.with_extension("fault"), "rehearsal-error").unwrap();
    let mut host = env.host_with(
        &new,
        &["attach", "-t", "main"],
        &["ARCADE_FAKE_VERSION=9.9.9"],
    );
    type_until_row_starting(&mut host, "echo one-$$", "one-");
    assert!(!env.replaced(), "{}", env.log());
    assert!(
        env.log().contains("upgrade to"),
        "it was tried: {}",
        env.log()
    );
    host.type_line("arcade run session.detach");
    assert_eq!(host.wait_exit(WAIT), Some(0));
    let mut host = env.host_with(
        &new,
        &["attach", "-t", "main"],
        &["ARCADE_FAKE_VERSION=9.9.9"],
    );
    type_until_row_starting(&mut host, "echo two-$$", "two-");
    assert!(!env.replaced(), "tried again: {}", env.log());
    assert_eq!(env.log().matches("upgrade to").count(), 1, "{}", env.log());
}

/// An older program never replaces a newer daemon.
#[test]
fn an_older_program_never_replaces_a_newer_daemon() {
    let env = Env::new();
    let old = env.copy_of_program("arcade-old");
    assert!(
        env.plain_env(
            Path::new(ARCADE),
            &["new", "-d", "-s", "main", "/bin/sh"],
            &["ARCADE_FAKE_VERSION=9.9.9"]
        )
        .status
        .success()
    );
    let mut host = env.host_with(
        &old,
        &["attach", "-t", "main"],
        &["ARCADE_FAKE_VERSION=0.0.1"],
    );
    type_until_row_starting(&mut host, "echo here-$$", "here-");
    assert!(!env.replaced(), "{}", env.log());
}

/// A daemon of a release from before `arcade upgrade` cannot hand its sessions over. The restart it
/// is offered keeps the session's name, its number of windows and the directories of its panes,
/// and runs against the real released programs (`scripts/fetch-old-releases.sh` puts them under
/// `.tools/old/`; without them the test says so and passes).
#[test]
fn a_daemon_from_before_the_feature_is_restarted_with_its_sessions_made_again() {
    for version in ["0.1.3", "0.1.4"] {
        let old = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.tools/old")
            .join(format!("arcade-{version}"));
        // A program fetched for another system (the directory is shared with a Linux container)
        // cannot run here.
        let runs = Command::new(&old)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !old.exists() || !runs {
            eprintln!(
                "skipped {version}: run scripts/fetch-old-releases.sh to fetch {}",
                old.display()
            );
            continue;
        }
        let env = Env::new();
        let start = env.dir.join("start-here");
        std::fs::create_dir_all(&start).unwrap();
        let mut command = Command::new(&old);
        command
            .args(["new", "-d", "-s", "work", "/bin/sh"])
            .env_clear()
            .current_dir(&start)
            .stdin(Stdio::null());
        for entry in env.env() {
            let (k, v) = entry.split_once('=').unwrap();
            command.env(k, v);
        }
        assert!(command.output().unwrap().status.success(), "{version}");
        // A second window, with its shell sent to another directory.
        let mut client = env.client("work", 100, 30);
        client
            .send_message(&arcade_proto::ClientMessage::Command {
                name: "window.new".to_string(),
                args: Vec::new(),
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        client.type_line("cd /usr");
        std::thread::sleep(Duration::from_millis(500));
        drop(client);
        // Without a yes (not a terminal, no --restart) nothing changes.
        let out = env.plain(&["upgrade"]);
        assert!(!out.status.success(), "{version}: {}", text(&out));
        assert!(
            text(&out).contains("2 window(s)"),
            "{version}: {}",
            text(&out)
        );
        assert!(text(&out).contains("/usr"), "{version}: {}", text(&out));
        assert!(
            env.sessions().contains("work: 2 windows"),
            "{version}: {}",
            env.sessions()
        );
        // With --restart the old daemon ends and the session is made again.
        // The program that runs the command is the one that is used, not one found on PATH.
        let here = env.copy_of_program("arcade-here");
        let out = env.plain_with(&here, &["upgrade", "--restart"]);
        assert!(out.status.success(), "{version}: {}", text(&out));
        let shown = here.canonicalize().unwrap().display().to_string();
        assert!(
            text(&out).contains(&format!("({shown})")),
            "{version}: {}",
            text(&out)
        );
        assert!(
            text(&out).contains("made again with 2 window(s)"),
            "{version}: {}",
            text(&out)
        );
        assert!(
            env.sessions().contains("work: 2 windows"),
            "{version}: {}",
            env.sessions()
        );
        assert!(
            env.log().contains(env!("CARGO_PKG_VERSION")),
            "{version}: {}",
            env.log()
        );
        // The shells of the new daemon: one in each directory the old panes had.
        let daemon = *env.daemon_pids().last().unwrap();
        let command = Command::new("ps")
            .args(["-o", "command=", "-p", &daemon.to_string()])
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&command.stdout).contains("arcade-here"),
            "{version}: the daemon is not the program that ran the command"
        );
        let table = Command::new("ps")
            .args(["-axo", "pid=,ppid="])
            .output()
            .unwrap();
        let mut pids: Vec<i32> = String::from_utf8_lossy(&table.stdout)
            .lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace().map(|n| n.parse::<i32>().ok());
                let (pid, ppid) = (f.next()??, f.next()??);
                (ppid == daemon as i32).then_some(pid)
            })
            .collect();
        pids.sort_unstable();
        let dirs: Vec<String> = pids
            .iter()
            .map(|pid| {
                if let Ok(p) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
                    return p.display().to_string();
                }
                let out = Command::new("lsof")
                    .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
                    .output()
                    .unwrap();
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .find_map(|l| l.strip_prefix('n').map(str::to_string))
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(dirs.len(), 2, "{version}: {dirs:?}");
        assert!(dirs[0].ends_with("start-here"), "{version}: {dirs:?}");
        assert_eq!(dirs[1], "/usr", "{version}: {dirs:?}");
        // Each tab is named after the directory its own shell started in, not the first one's.
        let mut screen = env.client("work", 100, 30);
        screen.wait_until(WAIT, |c| {
            format!("{} ", c.status_row()).contains(" usr  2 ")
        });
        let bar = format!("{} ", screen.status_row());
        assert!(bar.contains(" start-here  1 "), "{version}: {bar:?}");
        assert!(bar.contains(" usr  2 "), "{version}: {bar:?}");
    }
}

/// An upgrade while a pane is zoomed, in copy mode, and reports progress, in a window whose
/// broadcast is on: the zoom, the broadcast and the progress mark are kept, copy mode ends (the
/// screen is live again), and the shell answers.
#[test]
fn an_upgrade_keeps_a_zoomed_window_and_its_progress_and_ends_copy_mode() {
    let env = Env::new();
    // The progress glyph is read on the tab: the turns of a state with its number are tested
    // elsewhere, so the symbol stays here.
    // The window in view is the one with the report: its tab shows it only with the quiet
    // current tab off.
    env.set_config("[status]\nstate-number = \"replace\"\nquiet-current-tab = false\n");
    let new = env.copy_of_program("arcade-new");
    let mut host = env.host(Path::new(ARCADE), &["new", "-s", "main"]);
    host.wait_for_prompt().unwrap();
    let run = |args: &[&str]| {
        let mut all = vec!["run"];
        all.extend_from_slice(args);
        let out = env.plain(&all);
        assert!(out.status.success(), "{}", text(&out));
    };
    run(&["pane.split-right"]);
    run(&["pane.zoom"]);
    run(&["window.broadcast"]);
    host.type_line("printf '\\033]9;4;1;40\\033\\\\'; echo shell-$$");
    wait_for_row_starting(&mut host, "shell-");
    assert!(
        host.wait_until(WAIT, |h| h.screen_text().contains("[Z]")),
        "{}",
        host.screen_text()
    );
    run(&["copy.enter"]);
    assert!(
        host.wait_until(WAIT, |h| h.screen_text().contains("COPY")),
        "{}",
        host.screen_text()
    );

    let out = env.upgrade_to(&new);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("upgraded"), "{}", text(&out));

    type_until_row_starting(&mut host, "echo again-$$", "again-");
    let after = host.screen_text();
    assert!(after.contains("[Z]"), "{after}");
    assert!(after.contains("[B]"), "{after}");
    assert!(after.contains('\u{2584}'), "{after}");
    assert!(!after.contains("COPY"), "{after}");
    // A drag that was going on when the daemon was replaced is over: the motion and the release
    // that follow it move nothing and the shell is still answering.
    host.send(b"\x1b[<32;40;5M\x1b[<0;40;5m");
    type_until_row_starting(&mut host, "echo still-$$", "still-");
    assert!(host.screen_text().contains("[Z]"), "{}", host.screen_text());
}

/// A program that turned the keyboard protocol on (twice, the second time with every key
/// reported as a sequence) while the daemon was upgraded, turned it off after, and ended: the
/// next key typed at the shell is its own letter.
#[test]
fn a_key_after_a_program_that_pushed_keyboard_flags_through_an_upgrade_is_its_letter() {
    // (The old programs under `.tools/old`, 0.1.3 and 0.1.4, cannot hand their panes over at all:
    // `arcade upgrade` tells them to restart, which ends the programs, so no pane of theirs
    // reaches a new daemon with a program running in it.)
    let starts = vec![PathBuf::from(ARCADE)];
    let mut problems = Vec::new();
    for start in starts {
        let env = Env::new();
        let new = env.copy_of_program("arcade-new");
        let mut host = env.host(&start, &["new", "-s", "main"]);
        host.wait_for_prompt().unwrap();
        host.type_line(
            "stty raw -echo; printf '\\033[>1u\\033[>11u'; printf 'PUSHED-%s' ON; sleep 4; \
             printf '\\033[<u\\033[<u'; printf 'POPPED-%s' OFF; exec cat -vt",
        );
        wait_for_row_starting(&mut host, "PUSHED-ON");
        let out = env.upgrade_to(&new);
        if !out.status.success() {
            problems.push(format!(
                "{}: the upgrade failed: {}",
                start.display(),
                text(&out)
            ));
            continue;
        }
        let popped = host.wait_until(Duration::from_secs(15), |h| {
            h.screen_text().contains("POPPED-OFF")
        });
        if !popped {
            problems.push(format!(
                "{}: the program never ended:\n{}",
                start.display(),
                host.screen_text()
            ));
            continue;
        }
        // The host terminal sends a plain key; `cat` shows what the pane got.
        for _ in 0..3 {
            host.send(b"e");
            std::thread::sleep(Duration::from_millis(150));
        }
        host.wait_until(Duration::from_secs(2), |_| false);
        let screen = host.screen_text();
        let after = screen.split("POPPED-OFF").nth(1).unwrap_or("");
        let got: String = after.lines().take(3).collect();
        if !got.contains("eee") || got.contains("^[") || got.contains("M-") || got.contains("^R") {
            problems.push(format!("{}: the pane got {got:?}", start.display()));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// `upgrade --force` of the build that runs says what happened, in a line of its own, with the
/// client attached and without one: the upgrade ran, and the counts it kept are printed.
#[test]
fn a_forced_upgrade_of_the_same_build_says_what_happened() {
    let env = Env::new();
    let (live, client, _) = env.running_from_a_copy();
    env.install_another_build_over(&live);
    let out = env.plain_with(&live, &["upgrade"]);
    assert!(out.status.success(), "{}", text(&out));
    let mut client = Some(client);
    for attached in [true, false] {
        if !attached {
            client.take();
        }
        let out = env.plain_with(&live, &["upgrade", "--force"]);
        let shown = text(&out);
        assert!(out.status.success(), "attached {attached}: {shown}");
        let version = env!("CARGO_PKG_VERSION");
        assert!(
            shown.contains(&format!("upgraded {version} -> {version}: kept 1 sessions")),
            "attached {attached}: {shown}"
        );
        assert_eq!(
            shown.lines().filter(|l| l.starts_with("upgraded ")).count(),
            1,
            "{shown}"
        );
    }
}

/// A command that waits on a pane does not carry over an upgrade: the new program starts with no
/// connection but the ones attached. The wait ends at once with its own code and a message that
/// says to run it again, never hangs, and the daemon, its panes and a new wait work after it.
#[test]
fn a_wait_during_an_upgrade_ends_with_its_own_code_and_a_new_one_works_after() {
    use std::io::{BufRead, BufReader};

    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "stay", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let listing = String::from_utf8_lossy(&env.plain(&["list-panes"]).stdout).to_string();
    let pane = listing.split('\t').next().unwrap().to_string();
    let mut command = Command::new(ARCADE);
    command
        .args(["wait", "-t", &pane, "--output", "never", "--ready"])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for entry in env.env() {
        let (k, v) = entry.split_once('=').unwrap();
        command.env(k, v);
    }
    let mut child = command.spawn().unwrap();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut first = String::new();
    stderr.read_line(&mut first).unwrap();
    assert_eq!(first.trim(), "ready");
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the wait hung through the upgrade"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut message = String::new();
    std::io::Read::read_to_string(&mut stderr, &mut message).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(5), "{message}");
    assert!(message.contains("run it again"), "{message}");
    // The pane is still there, and a wait on it works with the new program.
    let again = env.plain(&[
        "wait",
        "-t",
        &pane,
        "--output",
        "never",
        "--timeout",
        "300ms",
    ]);
    assert_eq!(again.status.code(), Some(124), "{}", text(&again));
}

/// A pane that stayed after its program ended stays through an upgrade, with its screen, the code
/// the program ended with and what it was started with, so that it can be started again.
#[test]
fn a_pane_that_stayed_after_its_program_ended_is_still_there_after_an_upgrade() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "stay", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let made = env.plain(&[
        "new-window",
        "-t",
        "stay",
        "-d",
        "-R",
        "-P",
        "sh",
        "-c",
        "echo left-behind; exit 3",
    ]);
    assert!(made.status.success(), "{}", text(&made));
    let pane = text(&made).trim().to_string();
    let started = Instant::now();
    while !text(&env.plain(&["list-panes"])).contains("dead:3") {
        assert!(started.elapsed() < WAIT, "the pane never showed it ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    assert!(env.replaced(), "{}", env.log());
    let listing = text(&env.plain(&["list-panes"]));
    assert!(listing.contains("dead:3"), "{listing}");
    let shown = text(&env.plain(&["capture-pane", "-p", "-t", &pane]));
    assert!(shown.contains("left-behind"), "{shown}");
    assert!(shown.contains("Pane is dead (status 3"), "{shown}");
    let exit = env.plain(&["wait", "-t", &pane, "--exit"]);
    assert_eq!(text(&exit), "3\n");
    // What it was started with came along: it runs again, in the same pane.
    let again = env.plain(&["respawn-pane", "-t", &pane]);
    assert!(again.status.success(), "{}", text(&again));
    let exit = env.plain(&["wait", "-t", &pane, "--exit", "--timeout", "10s"]);
    assert_eq!(text(&exit), "3\n");
    let listing = text(&env.plain(&["list-panes"]));
    assert!(listing.contains(&format!("{pane}\t")), "{listing}");
}

/// A rehearsal whose program does not answer (the system was slow to start it, which was seen
/// once on a busy machine) is stopped early and tried once more, and the upgrade goes through.
#[test]
fn a_rehearsal_that_stalls_once_is_tried_again() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh"])
            .status
            .success()
    );
    std::fs::write(env.socket.with_extension("fault"), "rehearsal-hang").unwrap();
    let started = Instant::now();
    let out = env.upgrade_to(&new);
    assert!(out.status.success(), "{}{}", text(&out), env.log());
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    let log = env.log();
    assert!(
        log.contains("it had got as far as started; trying once more"),
        "{log}"
    );
    assert!(env.replaced(), "{log}");
    assert!(env.sessions().contains("main"), "{}", env.sessions());
}

/// What the author's daemon holds (four sessions' worth: twenty-one panes, each with a long
/// history) is upgraded while the machine is busy with more work than it has processors, and
/// the history and the panes are all still there.
#[test]
fn an_upgrade_of_twenty_one_panes_with_history_passes_on_a_busy_machine() {
    let env = Env::new();
    let fill = env.dir.join("fill.txt");
    let lines: String = (0..20_000)
        .map(|n| format!("\x1b[3{}m{n:06}\x1b[0m {}\n", 1 + n % 6, "x".repeat(64)))
        .collect();
    std::fs::write(&fill, lines).unwrap();
    let script = format!("cat {}; echo DONE-MARK; exec cat", fill.display());
    for n in 0..21 {
        let name = format!("p{n}");
        let out = env.plain(&["new", "-d", "-s", &name, "sh", "-c", &script]);
        assert!(out.status.success(), "{}", text(&out));
    }
    let listing = env.plain(&["list-panes"]);
    let panes: Vec<String> = text(&listing)
        .lines()
        .filter_map(|l| l.split('\t').next().map(str::to_string))
        .collect();
    assert_eq!(panes.len(), 21, "{}", text(&listing));
    for pane in &panes {
        let out = env.plain(&[
            "wait",
            "-t",
            pane,
            "--screen",
            "DONE-MARK",
            "--timeout",
            "120s",
        ]);
        assert!(out.status.success(), "pane {pane}: {}", text(&out));
    }
    let new = env.copy_of_program("arcade-new");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let workers: Vec<_> = (0..std::thread::available_parallelism().map_or(8, |n| n.get()) * 2)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut x = 1u64;
                while !stop.load(Ordering::Relaxed) {
                    x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                }
            })
        })
        .collect();
    let out = env.upgrade_to(&new);
    stop.store(true, Ordering::Relaxed);
    for w in workers {
        w.join().unwrap();
    }
    assert!(out.status.success(), "{}{}", text(&out), env.log());
    assert!(env.replaced(), "{}", env.log());
    let log = env.log();
    assert!(log.contains("rehearsal: "), "{log}");
    assert!(!log.contains("trying once more"), "{log}");
    let after = env.plain(&["list-panes"]);
    assert_eq!(text(&after).lines().count(), 21, "{}", text(&after));
    let history = env.plain(&["capture-pane", "-t", &panes[7], "-S", "-"]);
    let history = text(&history);
    assert!(
        history.contains("000000 xxxx"),
        "the first line of the history is gone"
    );
    assert!(history.contains("019999 xxxx"));
}

/// A copy of a pane's output into a command is not carried over an upgrade: the command sees the
/// end of its input and ends, and the pane goes on.
#[test]
fn a_pipe_pane_command_sees_the_end_of_its_input_at_an_upgrade() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh"])
            .status
            .success()
    );
    let listing = env.plain(&["list-panes"]);
    let pane = text(&listing).split('\t').next().unwrap().to_string();
    let done = env.dir.join("done");
    let out = env.plain(&[
        "pipe-pane",
        "-t",
        &pane,
        &format!("cat > /dev/null; touch {}", done.display()),
    ]);
    assert!(out.status.success(), "{}", text(&out));
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    let started = Instant::now();
    while !done.exists() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the command never saw the end of its input"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(env.sessions().contains("main"));
}

/// Every buffer, with its name and the order of the newest first, is there after an upgrade, and
/// the names go on from where they were.
#[test]
fn the_buffers_with_their_names_and_order_are_there_after_an_upgrade() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    for args in [
        vec!["set-buffer", "first"],
        vec!["set-buffer", "-b", "mine", "Việt\nNam"],
        vec!["set-buffer", "third"],
    ] {
        let o = env.plain(&args);
        assert!(o.status.success(), "{args:?}: {}", text(&o));
    }
    let before = text(&env.plain(&["list-buffers"]));
    assert_eq!(before.lines().count(), 3, "{before}");
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    assert!(env.replaced(), "{}", env.log());
    assert_eq!(text(&env.plain(&["list-buffers"])), before);
    assert_eq!(
        text(&env.plain(&["show-buffer", "-b", "mine"])),
        "Việt\nNam"
    );
    let o = env.plain(&["set-buffer", "after"]);
    assert!(o.status.success(), "{}", text(&o));
    let after = text(&env.plain(&["list-buffers"]));
    assert!(
        after.starts_with("buffer0002: 5 bytes: \"after\"\n"),
        "{after}"
    );
}

/// A popup is not carried over: it goes at the upgrade, and the window under it is as it was.
#[test]
fn a_popup_ends_at_an_upgrade_and_the_window_goes_on() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let listing = env.plain(&["list-panes"]);
    let pane = text(&listing).split('\t').next().unwrap().to_string();
    let made = env.plain(&["popup", "-P", "-t", &pane, "sleep", "600"]);
    assert!(made.status.success(), "{}", text(&made));
    assert_eq!(text(&env.plain(&["list-panes"])).lines().count(), 2);
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    assert!(env.replaced(), "{}", env.log());
    let after = text(&env.plain(&["list-panes"]));
    assert_eq!(after.lines().count(), 1, "{after}");
    assert!(after.starts_with(&format!("{pane}\t")), "{after}");
    // A popup can be made again over it.
    let again = env.plain(&["popup", "-P", "-t", &pane, "sleep", "600"]);
    assert!(again.status.success(), "{}", text(&again));
}

/// Whether no process with this number is left, not even one that ended and was not waited for
/// (a zombie still shows in `ps`).
fn process_is_gone(pid: &str) -> bool {
    let ps = Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output()
        .unwrap();
    String::from_utf8_lossy(&ps.stdout).trim().is_empty()
}

fn expect_process_gone(pid: &str, why: &str) {
    let started = Instant::now();
    while !process_is_gone(pid) {
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{why}: process {pid} is still there"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_for_pid(file: &Path) -> String {
    let started = Instant::now();
    loop {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if text.ends_with('\n') {
            return text.trim().to_string();
        }
        assert!(
            started.elapsed() < WAIT,
            "the command never wrote its number"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn first_pane(env: &Env) -> String {
    text(&env.plain(&["list-panes"]))
        .split('\t')
        .next()
        .unwrap()
        .to_string()
}

/// After an upgrade the command of a `pipe-pane` is not left as a process that nobody waits for.
#[test]
fn a_pipe_pane_command_that_ended_at_an_upgrade_is_not_left_as_a_zombie() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh"])
            .status
            .success()
    );
    let pane = first_pane(&env);
    let pidfile = env.dir.join("pid");
    let out = env.plain(&[
        "pipe-pane",
        "-t",
        &pane,
        &format!("echo $$ > {}; exec cat > /dev/null", pidfile.display()),
    ]);
    assert!(out.status.success(), "{}", text(&out));
    let pid = wait_for_pid(&pidfile);
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    expect_process_gone(&pid, "after the upgrade");
}

/// A `pipe-pane` command that does not end when its input ends is killed at an upgrade, with
/// what it started.
#[test]
fn a_pipe_pane_command_that_does_not_end_is_killed_at_an_upgrade() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh"])
            .status
            .success()
    );
    let pane = first_pane(&env);
    let pidfile = env.dir.join("pid");
    let out = env.plain(&[
        "pipe-pane",
        "-t",
        &pane,
        &format!("echo $$ > {}; exec sleep 600", pidfile.display()),
    ]);
    assert!(out.status.success(), "{}", text(&out));
    let pid = wait_for_pid(&pidfile);
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    expect_process_gone(&pid, "after the upgrade");
}

/// A `pipe-pane` command does not outlive the daemon.
#[test]
fn a_pipe_pane_command_does_not_outlive_kill_server() {
    let env = Env::new();
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh"])
            .status
            .success()
    );
    let pane = first_pane(&env);
    let pidfile = env.dir.join("pid");
    let out = env.plain(&[
        "pipe-pane",
        "-t",
        &pane,
        &format!("echo $$ > {}; exec sleep 600", pidfile.display()),
    ]);
    assert!(out.status.success(), "{}", text(&out));
    let pid = wait_for_pid(&pidfile);
    assert!(env.plain(&["kill-server"]).status.success());
    expect_process_gone(&pid, "after kill-server");
}

fn status_command_config(env: &Env, pidfile: &Path) {
    env.set_config(&format!(
        "[status]\nright = \"{{command:c}}\"\n[status.command.c]\nrun = \"echo $$ > {}; exec sleep 600\"\ninterval = \"60s\"\ntimeout = \"300s\"\n",
        pidfile.display()
    ));
}

/// The command of the right side of the bar does not outlive the daemon.
#[test]
fn a_status_command_does_not_outlive_kill_server() {
    let env = Env::new();
    let pidfile = env.dir.join("status-pid");
    status_command_config(&env, &pidfile);
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let _client = env.client("main", 100, 30);
    let pid = wait_for_pid(&pidfile);
    assert!(env.plain(&["kill-server"]).status.success());
    expect_process_gone(&pid, "after kill-server");
}

/// The command of the right side of the bar that runs at an upgrade is killed and waited for.
#[test]
fn a_status_command_that_runs_at_an_upgrade_is_killed_and_waited_for() {
    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    let pidfile = env.dir.join("status-pid");
    status_command_config(&env, &pidfile);
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let _client = env.client("main", 100, 30);
    let pid = wait_for_pid(&pidfile);
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
    expect_process_gone(&pid, "after the upgrade");
}

/// A `send-keys` that is still sending is not cut by an upgrade: the upgrade is refused, says why,
/// and the send goes on.
#[test]
fn an_upgrade_is_refused_while_a_send_keys_is_still_sending() {
    use std::io::Write;

    let env = Env::new();
    let new = env.copy_of_program("arcade-new");
    let out_file = env.dir.join("received");
    let script = format!(
        "stty raw -echo; sleep 4; head -c 1500000 > {}; echo finished; sleep 600",
        out_file.display()
    );
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", &script])
            .status
            .success()
    );
    let pane = first_pane(&env);
    let mut command = Command::new(ARCADE);
    command
        .args(["send-keys", "-l", "--stdin", "-t", &pane])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for entry in env.env() {
        let (k, v) = entry.split_once('=').unwrap();
        command.env(k, v);
    }
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&vec![b'z'; 1_500_000]);
    });
    std::thread::sleep(Duration::from_millis(1500));
    let refused = env.upgrade_to(&new);
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(text(&refused).contains("send-keys"), "{}", text(&refused));
    assert!(!env.replaced(), "{}", env.log());
    writer.join().unwrap();
    let sent = child.wait_with_output().unwrap();
    assert!(sent.status.success(), "{}", text(&sent));
    let started = Instant::now();
    while std::fs::metadata(&out_file).map(|m| m.len()).unwrap_or(0) < 1_500_000 {
        assert!(started.elapsed() < WAIT, "the send was cut");
        std::thread::sleep(Duration::from_millis(50));
    }
    // With nothing left to send, the upgrade goes through.
    let upgraded = env.upgrade_to(&new);
    assert!(upgraded.status.success(), "{}", text(&upgraded));
}

/// The first run of a new program can take very long (the system scans a program it has not seen).
/// The daemon runs it once before the rehearsal, with no limit, and goes on serving meanwhile: the
/// screens, the keys and the commands all answer during the wait, and the upgrade goes through.
#[test]
fn a_new_program_that_stalls_on_its_first_run_does_not_stop_the_daemon() {
    let env = Env::new();
    let count = env.dir.join("runs");
    let slow = env.dir.join("arcade-slow");
    // The first run is the one of the `arcade upgrade` command, which asks for the version
    // itself; the second is the daemon's, and stalls.
    std::fs::write(
        &slow,
        format!(
            "#!/bin/sh\nn=$(cat {c} 2>/dev/null || echo 0)\nn=$((n+1))\necho $n > {c}\nif [ $n -eq 2 ]; then sleep 20; fi\nexec {real} \"$@\"\n",
            c = count.display(),
            real = ARCADE
        ),
    )
    .unwrap();
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let mut client = env.client("main", 100, 30);
    let started = Instant::now();
    std::thread::scope(|scope| {
        let upgrading = scope.spawn(|| env.upgrade_to(&slow));
        std::thread::sleep(Duration::from_secs(3));
        let mut slowest = Duration::ZERO;
        while started.elapsed() < Duration::from_secs(15) {
            let before = Instant::now();
            let o = env.plain(&["list-panes"]);
            assert!(o.status.success(), "{}", text(&o));
            client.send(b"a");
            slowest = slowest.max(before.elapsed());
            std::thread::sleep(Duration::from_millis(500));
        }
        assert!(
            slowest < Duration::from_secs(2),
            "the daemon stood still for {slowest:?} while the new program started"
        );
        assert!(
            !env.replaced(),
            "the upgrade came before the first run ended"
        );
        let out = upgrading.join().unwrap();
        assert!(out.status.success(), "{}\n{}", text(&out), env.log());
    });
    assert!(env.replaced(), "{}", env.log());
    assert!(env.sessions().contains("main"), "{}", env.sessions());
}

/// The right side of the status bar is looked at, and its commands run, only while some session
/// has a client to see it (as tmux runs `#()` only when it draws).
#[test]
fn a_status_command_runs_only_while_someone_is_attached() {
    let env = Env::new();
    let counter = env.dir.join("runs");
    env.set_config(&format!(
        "[status]\nright = \"{{command:c}}\"\nright-interval = \"1s\"\n[status.command.c]\nrun = \"echo x >> {}; echo ok\"\ninterval = \"1s\"\ntimeout = \"5s\"\n",
        counter.display()
    ));
    assert!(
        env.plain(&["new", "-d", "-s", "main", "/bin/sh", "-c", "sleep 600"])
            .status
            .success()
    );
    let runs = |file: &Path| {
        std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .count()
    };
    // The session was made by a client that left at once; a run begun in that moment may be
    // finishing.
    std::thread::sleep(Duration::from_millis(1500));
    let at_rest = runs(&counter);
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(
        runs(&counter),
        at_rest,
        "the command ran with nobody attached"
    );
    let client = env.client("main", 100, 30);
    let started = Instant::now();
    while runs(&counter) < at_rest + 2 {
        assert!(
            started.elapsed() < WAIT,
            "the command never ran for an attached client"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(client);
    std::thread::sleep(Duration::from_millis(1500));
    let after_detach = runs(&counter);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(
        runs(&counter),
        after_detach,
        "the command went on running after the client left"
    );
}
