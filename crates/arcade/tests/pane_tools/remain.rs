//! A pane that stays after its program ended (`-R`, `[panes] remain-on-exit`), and `respawn-pane`
//! and `respawn-window`: the real commands against a daemon on a private socket.

use std::time::{Duration, Instant};

use arcade_testkit::{Screened, TestDaemon, WAIT};

use crate::common::*;

fn ok(daemon: &TestDaemon, args: &[&str]) -> String {
    let o = run(daemon, None, args);
    assert_eq!(code(&o), 0, "{args:?}: {}", err(&o));
    out(&o)
}

fn fails(daemon: &TestDaemon, args: &[&str]) -> (i32, String) {
    let o = run(daemon, None, args);
    assert_ne!(code(&o), 0, "{args:?} worked: {}", out(&o));
    (code(&o), err(&o))
}

fn made(daemon: &TestDaemon, args: &[&str]) -> String {
    ok(daemon, args).trim().to_string()
}

fn state_of(daemon: &TestDaemon, pane: &str) -> Option<String> {
    panes(daemon)
        .into_iter()
        .find(|p| p.id.to_string() == pane)
        .map(|p| p.state)
}

/// Wait until the pane's row of `list-panes` says `state`.
fn expect_state(daemon: &TestDaemon, pane: &str, state: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let now = state_of(daemon, pane);
        if now.as_deref() == Some(state) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "pane {pane} never showed state {state:?}, it shows {now:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn window_count(daemon: &TestDaemon, session: &str) -> usize {
    ok(daemon, &["list-windows", "-t", session]).lines().count()
}

#[test]
fn a_pane_made_with_r_stays_after_its_program_ends_with_its_output_and_the_code() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-R",
            "-P",
            "sh",
            "-c",
            "echo built-fine; echo oops-here >&2; exit 2",
        ],
    );
    // The code comes the same whether the wait began before the end or after it.
    let o = run(
        &daemon,
        None,
        &["wait", "-t", &pane, "--exit", "--timeout", "10s"],
    );
    assert_eq!((code(&o), out(&o).as_str()), (0, "2\n"), "{}", err(&o));
    expect_state(&daemon, &pane, "dead:2");
    let text = capture_until(&daemon, &pane, &[], |t| t.contains("Pane is dead"));
    assert!(text.contains("built-fine"), "{text}");
    assert!(text.contains("oops-here"), "{text}");
    assert!(
        text.lines()
            .any(|l| l.starts_with("Pane is dead (status 2, ")),
        "{text}"
    );
    // The window did not close.
    assert_eq!(window_count(&daemon, "keeper"), 2);
    let json = ok(&daemon, &["list-panes", "--json"]);
    assert!(
        json.contains(&format!("\"pane\":{pane},"))
            && json.contains("\"dead\":true,\"exit_status\":2,\"popup\":false"),
        "{json}"
    );
    // A wait on it later still gets the code at once.
    let o = run(
        &daemon,
        None,
        &["wait", "-t", &pane, "--exit", "--timeout", "10s"],
    );
    assert_eq!((code(&o), out(&o).as_str()), (0, "2\n"), "{}", err(&o));
}

#[test]
fn a_pane_made_without_r_closes_with_its_window() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-P",
            "sh",
            "-c",
            "echo gone; exit 2",
        ],
    );
    let deadline = Instant::now() + WAIT;
    while state_of(&daemon, &pane).is_some() {
        assert!(Instant::now() < deadline, "the pane stayed");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(window_count(&daemon, "keeper"), 1);
}

#[test]
fn a_split_made_with_r_stays_too_and_a_signal_is_told_as_one() {
    let daemon = TestDaemon::start();
    let (_client, first) = session_running(&daemon, "main", "sleep 60");
    let pane = made(
        &daemon,
        &[
            "split-window",
            "-t",
            &first.to_string(),
            "-d",
            "-R",
            "-P",
            "sh",
            "-c",
            "echo before; kill -9 $$",
        ],
    );
    expect_state(&daemon, &pane, "dead:137");
    let text = capture_until(&daemon, &pane, &[], |t| t.contains("Pane is dead"));
    assert!(text.contains("before"), "{text}");
    assert!(
        text.lines()
            .any(|l| l.starts_with("Pane is dead (signal 9, ")),
        "{text}"
    );
    // The other pane is untouched and both are listed.
    assert_eq!(panes(&daemon).len(), 2);
}

#[test]
fn a_wait_that_began_before_the_end_gets_the_code_and_the_others_are_told_it_ended() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-R",
            "-P",
            "sh",
            "-c",
            "sleep 1; exit 3",
        ],
    );
    let exit = background(&daemon, None, &["wait", "-t", &pane, "--exit", "--ready"]);
    exit.wait_ready();
    let (code_, lines, _) = exit.finish();
    assert_eq!((code_, lines), (0, vec!["3".to_string()]));
    // What can never come now is an answer, not a wait for ever.
    for condition in [
        &["--output", "never"][..],
        &["--idle", "1s"][..],
        &["--notify"][..],
    ] {
        let mut args = vec!["wait", "-t", pane.as_str()];
        args.extend_from_slice(condition);
        let (code_, message) = fails(&daemon, &args);
        assert_eq!(code_, 3, "{args:?}: {message}");
        assert!(message.contains("ended"), "{message}");
    }
    // What is on the screen can still be waited for.
    let o = run(
        &daemon,
        None,
        &[
            "wait",
            "-t",
            &pane,
            "--screen",
            "Pane is dead",
            "--timeout",
            "10s",
        ],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let (code_, _) = fails(&daemon, &["wait", "-t", &pane, "--screen", "never-there"]);
    assert_eq!(code_, 3);
    expect_no_waits(&daemon);
}

#[test]
fn keys_are_not_sent_to_a_pane_that_ended_and_pipes_are_refused() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-R",
            "-P",
            "sh",
            "-c",
            "exit 0",
        ],
    );
    expect_state(&daemon, &pane, "dead:0");
    let (code_, message) = fails(&daemon, &["send-keys", "-t", &pane, "hello", "Enter"]);
    assert_eq!(code_, 1);
    assert!(message.contains("dead"), "{message}");
    let (_, message) = fails(&daemon, &["pipe-pane", "-t", &pane, "cat >/dev/null"]);
    assert!(message.contains("dead"), "{message}");
}

#[test]
fn a_key_typed_in_a_pane_that_ended_closes_it_and_no_key_reaches_a_program() {
    let daemon = TestDaemon::start();
    let (mut client, _first) = session_running(&daemon, "main", "sleep 60");
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "main",
            "-R",
            "-P",
            "sh",
            "-c",
            "echo last-words",
        ],
    );
    expect_state(&daemon, &pane, "dead:0");
    client.wait_for_text("Pane is dead").unwrap();
    assert_eq!(window_count(&daemon, "main"), 2);
    // The prefix key and a command of its own do not close it: they are not typing.
    client.send(b"\x1b[109;5u");
    client.send(b"n");
    client.send(b"\x1b[109;5u");
    client.send(b"p");
    client.wait_for_text("Pane is dead").unwrap();
    assert!(state_of(&daemon, &pane).is_some());
    client.send(b"x");
    let deadline = Instant::now() + WAIT;
    while state_of(&daemon, &pane).is_some() {
        assert!(Instant::now() < deadline, "the key did not close the pane");
        client.read_more(Instant::now() + Duration::from_millis(50));
    }
    assert_eq!(window_count(&daemon, "main"), 1);
}

#[test]
fn respawn_pane_starts_the_same_command_again_in_the_same_pane() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let log = daemon.dir().join("runs");
    let script = format!(
        "echo run >> {0}; echo count $(wc -l < {0}); exit 1",
        log.display()
    );
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-R",
            "-P",
            "sh",
            "-c",
            &script,
        ],
    );
    expect_state(&daemon, &pane, "dead:1");
    let first = capture_until(&daemon, &pane, &[], |t| t.contains("Pane is dead"));
    assert!(first.contains("count 1"), "{first}");
    let before = panes(&daemon).len();

    ok(&daemon, &["respawn-pane", "-t", &pane]);
    let second = capture_until(&daemon, &pane, &[], |t| {
        t.contains("count 2") && t.contains("Pane is dead")
    });
    // The screen started over, and the pane kept its number and its place.
    assert!(!second.contains("count 1"), "{second}");
    assert_eq!(panes(&daemon).len(), before);
    expect_state(&daemon, &pane, "dead:1");

    // A new command instead, and a directory.
    let dir = std::env::temp_dir().canonicalize().unwrap();
    ok(
        &daemon,
        &[
            "respawn-pane",
            "-t",
            &pane,
            "-c",
            dir.to_str().unwrap(),
            "sh",
            "-c",
            "pwd; exit 4",
        ],
    );
    expect_state(&daemon, &pane, "dead:4");
    let third = capture_until(&daemon, &pane, &[], |t| t.contains("Pane is dead"));
    assert!(third.contains(dir.to_str().unwrap()), "{third}");
    let o = run(&daemon, None, &["wait", "-t", &pane, "--exit"]);
    assert_eq!(out(&o), "4\n");
}

#[test]
fn respawn_pane_needs_k_for_a_program_that_runs_and_then_ends_it() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-P",
            "sh",
            "-c",
            "echo first; sleep 600",
        ],
    );
    capture_until(&daemon, &pane, &[], |t| t.contains("first"));
    let (code_, message) = fails(&daemon, &["respawn-pane", "-t", &pane]);
    assert_eq!(code_, 1);
    assert!(message.contains("-k"), "{message}");
    // A wait on the exit of the old program is told how it was ended.
    let exit = background(&daemon, None, &["wait", "-t", &pane, "--exit", "--ready"]);
    exit.wait_ready();
    ok(
        &daemon,
        &[
            "respawn-pane",
            "-t",
            &pane,
            "-k",
            "sh",
            "-c",
            "echo second; sleep 600",
        ],
    );
    let (code_, lines, _) = exit.finish();
    assert_eq!((code_, lines), (0, vec!["137".to_string()]));
    let text = capture_until(&daemon, &pane, &[], |t| t.contains("second"));
    assert!(!text.contains("first"), "{text}");
    assert_eq!(state_of(&daemon, &pane).as_deref(), Some(""));
    // The new program is the pane's and can be written to.
    ok(&daemon, &["respawn-pane", "-t", &pane, "-k", "cat"]);
    std::thread::sleep(Duration::from_millis(200));
    ok(&daemon, &["send-keys", "-t", &pane, "typed-in", "Enter"]);
    capture_until(&daemon, &pane, &[], |t| t.matches("typed-in").count() >= 2);
}

#[test]
fn respawn_window_starts_every_pane_of_a_window_that_has_ended() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let one = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-R",
            "-P",
            "-n",
            "job",
            "sh",
            "-c",
            "echo a-ran; exit 5",
        ],
    );
    let two = made(
        &daemon,
        &[
            "split-window",
            "-t",
            &one,
            "-d",
            "-R",
            "-P",
            "sh",
            "-c",
            "echo b-ran; exit 6",
        ],
    );
    expect_state(&daemon, &one, "dead:5");
    expect_state(&daemon, &two, "dead:6");
    // A command is for one pane; the window has two.
    let (_, message) = fails(
        &daemon,
        &["respawn-window", "-t", "keeper:job", "echo", "x"],
    );
    assert!(message.contains("respawn-pane"), "{message}");
    ok(&daemon, &["respawn-window", "-t", "keeper:job"]);
    capture_until(&daemon, &one, &[], |t| {
        t.matches("a-ran").count() == 1 && t.contains("Pane is dead")
    });
    capture_until(&daemon, &two, &[], |t| {
        t.matches("b-ran").count() == 1 && t.contains("Pane is dead")
    });
    assert_eq!(panes(&daemon).len(), 3);
}

#[test]
fn respawn_window_without_k_refuses_a_window_that_still_runs() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let pane = made(
        &daemon,
        &[
            "new-window",
            "-t",
            "keeper",
            "-d",
            "-P",
            "-n",
            "busy",
            "sleep",
            "600",
        ],
    );
    let (_, message) = fails(&daemon, &["respawn-window", "-t", "keeper:busy"]);
    assert!(message.contains("-k"), "{message}");
    ok(
        &daemon,
        &[
            "respawn-window",
            "-k",
            "-t",
            "keeper:busy",
            "sh",
            "-c",
            "echo again; sleep 600",
        ],
    );
    let text = capture_until(&daemon, &pane, &[], |t| t.contains("again"));
    assert!(text.contains("again"));
}

#[test]
fn the_setting_keeps_every_pane_and_a_dead_pane_can_be_closed_by_name() {
    let daemon = TestDaemon::start_with(|c| c.config.remain_on_exit = true);
    let _keeper = keeper(&daemon);
    let (_client, first) = session_running(&daemon, "main", "echo only-pane; exit 7");
    let first = first.to_string();
    expect_state(&daemon, &first, "dead:7");
    let text = capture_until(&daemon, &first, &[], |t| t.contains("Pane is dead"));
    assert!(text.contains("only-pane"), "{text}");
    // The session is still there with its one pane: the last pane of a session stays too.
    assert_eq!(
        panes(&daemon)
            .iter()
            .filter(|p| p.session == "main")
            .count(),
        1
    );
    ok(&daemon, &["kill-pane", "-t", &first]);
    let deadline = Instant::now() + WAIT;
    while state_of(&daemon, &first).is_some() {
        assert!(Instant::now() < deadline, "kill-pane did not close it");
        std::thread::sleep(Duration::from_millis(20));
    }
}
