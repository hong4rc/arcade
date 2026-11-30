//! `arcade pipe-pane`: a copy of what a pane prints goes to a command, without slowing the pane,
//! with a mark on the tab while it runs and a word about every byte that was dropped.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use arcade_testkit::{Screened, TestDaemon, WAIT};

use crate::common::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("arc-pipe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ok(daemon: &TestDaemon, pane: Option<u64>, args: &[&str]) -> String {
    let o = run(daemon, pane, args);
    assert_eq!(code(&o), 0, "{args:?}: {}", err(&o));
    out(&o)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).to_string()
}

/// A pane that prints a line for every line it is sent.
fn echoing(daemon: &TestDaemon) -> (arcade_testkit::TestClient, u64) {
    session_running(daemon, "main", "while read l; do echo \"got-$l\"; done")
}

fn say(daemon: &TestDaemon, pane: u64, word: &str) {
    ok(
        daemon,
        None,
        &["send-keys", "-t", &pane.to_string(), "-l", word],
    );
    ok(
        daemon,
        None,
        &["send-keys", "-t", &pane.to_string(), "Enter"],
    );
}

#[test]
fn everything_the_pane_prints_goes_to_the_command_until_it_is_stopped() {
    let daemon = TestDaemon::start();
    let (_c, pane) = echoing(&daemon);
    let p = pane.to_string();
    let dir = scratch("copy");
    let file = dir.join("out");
    ok(
        &daemon,
        None,
        &["pipe-pane", "-t", &p, &format!("cat >> {}", file.display())],
    );
    say(&daemon, pane, "alpha");
    until("alpha in the file", || read(&file).contains("got-alpha"));
    // The bytes are the pane's own, the typed line echoed by the terminal included.
    assert!(read(&file).contains("alpha"));
    // No command: the copy stops, and what comes later is not in the file.
    ok(&daemon, None, &["pipe-pane", "-t", &p]);
    say(&daemon, pane, "beta");
    capture_until(&daemon, &p, &[], |t| t.contains("got-beta"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!read(&file).contains("beta"), "{}", read(&file));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_command_replaces_the_old_one_and_dash_o_turns_it_on_and_off() {
    let daemon = TestDaemon::start();
    let (_c, pane) = echoing(&daemon);
    let p = pane.to_string();
    let dir = scratch("replace");
    let (one, two) = (dir.join("one"), dir.join("two"));
    ok(
        &daemon,
        None,
        &["pipe-pane", "-t", &p, &format!("cat >> {}", one.display())],
    );
    ok(
        &daemon,
        None,
        &["pipe-pane", "-t", &p, &format!("cat >> {}", two.display())],
    );
    say(&daemon, pane, "first");
    until("first in two", || read(&two).contains("got-first"));
    assert!(
        !read(&one).contains("first"),
        "the old command was replaced"
    );
    // -o with one running closes it; -o with none opens it.
    ok(
        &daemon,
        None,
        &[
            "pipe-pane",
            "-t",
            &p,
            "-o",
            &format!("cat >> {}", one.display()),
        ],
    );
    say(&daemon, pane, "second");
    capture_until(&daemon, &p, &[], |t| t.contains("got-second"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!read(&two).contains("second") && !read(&one).contains("second"));
    ok(
        &daemon,
        None,
        &[
            "pipe-pane",
            "-t",
            &p,
            "-o",
            &format!("cat >> {}", one.display()),
        ],
    );
    say(&daemon, pane, "third");
    until("third in one", || read(&one).contains("got-third"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_runs_with_the_pane_in_its_environment_and_its_directory() {
    let daemon = TestDaemon::start();
    let dir = scratch("env");
    let (_c, pane) = session_running(&daemon, "main", "sleep 60");
    let file = dir.join("env");
    ok(
        &daemon,
        None,
        &[
            "pipe-pane",
            "-t",
            &pane.to_string(),
            &format!(
                "echo \"$ARCADE_PANE $(pwd)\" > {}; cat > /dev/null",
                file.display()
            ),
        ],
    );
    until("the command wrote", || {
        read(&file).starts_with(&pane.to_string())
    });
    assert!(read(&file).trim_end().len() > pane.to_string().len() + 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tab_has_a_mark_while_a_pane_is_copied_and_loses_it_when_the_copy_stops_or_ends() {
    let daemon = TestDaemon::start();
    let (mut client, pane) = session_running(&daemon, "main", "sleep 60");
    let p = pane.to_string();
    assert!(!client.status_row().contains("[P]"));
    ok(&daemon, None, &["pipe-pane", "-t", &p, "cat > /dev/null"]);
    assert!(
        client.wait_until(WAIT, |c| c.status_row().contains("[P]")),
        "{}",
        client.status_row()
    );
    ok(&daemon, None, &["pipe-pane", "-t", &p]);
    assert!(client.wait_until(WAIT, |c| !c.status_row().contains("[P]")));
    // A command that ends by itself ends the copy and the mark, and the log says so.
    ok(&daemon, None, &["pipe-pane", "-t", &p, "true"]);
    until("the log says the command ended", || {
        ok(&daemon, None, &["window", "log"]).contains("the command ended")
    });
    assert!(client.wait_until(WAIT, |c| !c.status_row().contains("[P]")));
    let log = ok(&daemon, None, &["window", "log"]);
    assert!(log.contains("the command ended"), "{log}");
    assert!(
        log.contains(&format!("pipe-pane of pane {pane}: started")),
        "{log}"
    );
}

#[test]
fn a_pane_that_closes_ends_the_command_after_it_has_read_what_was_left() {
    let daemon = TestDaemon::start();
    let dir = scratch("close");
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    let second: u64 = ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &first.to_string(),
            "-P",
            "echo last-words; sleep 60",
        ],
    )
    .trim()
    .parse()
    .unwrap();
    let (file, done) = (dir.join("out"), dir.join("done"));
    ok(
        &daemon,
        None,
        &[
            "pipe-pane",
            "-t",
            &second.to_string(),
            &format!("cat >> {}; touch {}", file.display(), done.display()),
        ],
    );
    // What is printed after the pipe is there goes through.
    ok(
        &daemon,
        None,
        &["send-keys", "-t", &second.to_string(), "-l", "typed-after"],
    );
    until("the typed text", || read(&file).contains("typed-after"));
    ok(&daemon, None, &["kill-pane", "-t", &second.to_string()]);
    until("the command ended with the pane", || done.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_command_that_reads_slowly_never_slows_the_pane_and_what_was_dropped_is_said_twice() {
    let daemon = TestDaemon::start();
    let dir = scratch("slow");
    let trigger = dir.join("go");
    let script = format!(
        "while [ ! -e {t} ]; do sleep 0.05; done; head -c 24000000 /dev/zero | tr '\\\\0' 'a'; echo; echo FLOOD-DONE; while [ ! -e {t}2 ]; do sleep 0.05; done; echo AFTER-FLOOD; sleep 60",
        t = trigger.display()
    );
    let (_c, pane) = session_running(&daemon, "main", &script);
    let p = pane.to_string();
    let file = dir.join("out");
    // The command sleeps before it reads: the queue fills and bytes are dropped.
    ok(
        &daemon,
        None,
        &[
            "pipe-pane",
            "-t",
            &p,
            &format!("sleep 3; cat >> {}", file.display()),
        ],
    );
    let started = Instant::now();
    std::fs::write(&trigger, "").unwrap();
    capture_until(&daemon, &p, &[], |t| t.contains("FLOOD-DONE"));
    let flood = started.elapsed();
    assert!(
        flood < Duration::from_secs(2) + WAIT / 4,
        "24 MB into a pane whose copy is stuck took {flood:?}"
    );
    // The daemon answers other commands at once.
    let asked = Instant::now();
    ok(&daemon, None, &["list-panes"]);
    assert!(asked.elapsed() < Duration::from_secs(1));
    // The command wakes and drains; the next bytes that fit bring the line about the loss.
    until("the file holds what the command read", || {
        std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0) > 1_000_000
    });
    std::thread::sleep(Duration::from_millis(500));
    std::fs::write(dir.join("go2"), "").unwrap();
    until("the line about the loss is in the stream", || {
        read(&file).contains("bytes of the pane were dropped")
    });
    until("AFTER-FLOOD follows it", || {
        read(&file).contains("AFTER-FLOOD")
    });
    let text = read(&file);
    assert!(
        text.find("bytes of the pane were dropped").unwrap() < text.find("AFTER-FLOOD").unwrap()
    );
    let log = ok(&daemon, None, &["window", "log"]);
    assert!(
        log.contains("bytes dropped, the command did not read fast enough"),
        "{log}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn usage_mistakes_are_refused_and_outside_a_pane_there_is_no_guess() {
    let daemon = TestDaemon::start();
    let (_c, _pane) = session_running(&daemon, "main", "sleep 60");
    let o = run(&daemon, None, &["pipe-pane", "cat"]);
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("-t"), "{}", err(&o));
    let o = run(&daemon, None, &["pipe-pane", "-I", "-t", "1", "cat"]);
    assert_eq!(code(&o), 2, "{}", err(&o));
    let o = run(&daemon, None, &["pipe-pane", "-t", "99999", "cat"]);
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("no such pane"), "{}", err(&o));
}

/// A command that never reads loses bytes: the loss is in `window log` as soon as it begins, not
/// only once the queue has room again (which never comes for a command that does not read).
#[test]
fn a_pipe_that_never_reads_is_said_to_lose_bytes_in_the_window_log() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(
        &daemon,
        "drp",
        "read x; head -c 20000000 /dev/zero | tr '\\0' 'a'; echo; echo END; sleep 60",
    );
    let p = pane.to_string();
    let o = run(&daemon, None, &["pipe-pane", "-t", &p, "sleep 600"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = run(&daemon, None, &["send-keys", "-t", &p, "Enter"]);
    assert_eq!(code(&o), 0);
    capture_until(&daemon, &p, &[], |t| t.contains("END"));
    std::thread::sleep(Duration::from_millis(500));
    let log = out(&run(&daemon, None, &["window", "log"]));
    assert!(
        log.contains("dropped"),
        "20 MB went past a 4 MiB queue and the log says nothing:\n{log}"
    );
}
