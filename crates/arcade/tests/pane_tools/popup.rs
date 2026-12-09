//! `arcade popup`: a floating pane that `list-panes`, `capture-pane`, `send-keys` and `wait`
//! reach by its number, and that closes or stays by how its command ended.

use std::time::{Duration, Instant};

use arcade_testkit::{AttachOptions, TestDaemon, WAIT};

use crate::common::*;

fn ok(daemon: &TestDaemon, args: &[&str]) -> String {
    let o = run(daemon, None, args);
    assert_eq!(code(&o), 0, "{args:?}: {}", err(&o));
    out(&o)
}

fn fails(daemon: &TestDaemon, args: &[&str]) -> String {
    let o = run(daemon, None, args);
    assert_ne!(code(&o), 0, "{args:?} worked: {}", out(&o));
    err(&o)
}

/// Open a popup over the pane and give back its number.
fn popup(daemon: &TestDaemon, over: u64, extra: &[&str]) -> String {
    let over = over.to_string();
    let mut args = vec!["popup", "-P", "-t", &over];
    args.extend_from_slice(extra);
    ok(daemon, &args).trim().to_string()
}

fn state_of(daemon: &TestDaemon, pane: &str) -> Option<String> {
    panes(daemon)
        .into_iter()
        .find(|p| p.id.to_string() == pane)
        .map(|p| p.state)
}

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

fn expect_gone(daemon: &TestDaemon, pane: &str) {
    let deadline = Instant::now() + WAIT;
    while state_of(daemon, pane).is_some() {
        assert!(
            Instant::now() < deadline,
            "the popup pane {pane} is still listed"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_popup_is_listed_as_a_popup_and_its_output_and_keys_go_by_its_number() {
    let daemon = TestDaemon::start();
    let (_client, base) = session_running(&daemon, "s", "sleep 600");
    let id = popup(
        &daemon,
        base,
        &["-T", "reader", "sh", "-c", "echo popup-up; cat"],
    );
    assert_ne!(id, base.to_string());
    expect_state(&daemon, &id, "popup");
    let rows = panes(&daemon);
    // The pane under it keeps its place; the popup comes after the panes of the layout.
    let under = rows.iter().find(|p| p.id == base).unwrap();
    assert_eq!(
        (under.position, under.focus, under.state.as_str()),
        (0, true, "")
    );
    let top = rows.iter().find(|p| p.id.to_string() == id).unwrap();
    assert_eq!((top.position, top.focus), (1, false));
    // Half of a 100 by 29 window, less the frame: 48 by 12.
    assert_eq!(top.size, "48x12", "{top:?}");
    capture_until(&daemon, &id, &[], |t| t.contains("popup-up"));
    ok(
        &daemon,
        &["send-keys", "-l", "-t", &id, "typed-into-popup\n"],
    );
    let text = capture_until(&daemon, &id, &[], |t| t.contains("typed-into-popup"));
    assert!(!text.is_empty());
    // What sits under it did not get the keys.
    let below = ok(&daemon, &["capture-pane", "-p", "-t", &base.to_string()]);
    assert!(!below.contains("typed-into-popup"), "{below}");
}

#[test]
fn a_popup_without_e_closes_when_its_command_succeeds_and_stays_when_it_fails() {
    let daemon = TestDaemon::start();
    let (_client, base) = session_running(&daemon, "s", "sleep 600");
    let good = popup(&daemon, base, &["sh", "-c", "echo fine"]);
    expect_gone(&daemon, &good);
    let bad = popup(&daemon, base, &["sh", "-c", "echo broken; exit 3"]);
    expect_state(&daemon, &bad, "dead:3 popup");
    let text = capture_until(&daemon, &bad, &[], |t| t.contains("Pane is dead"));
    assert!(text.contains("broken"), "{text}");
    let o = run(
        &daemon,
        None,
        &["wait", "-t", &bad, "--exit", "--timeout", "10s"],
    );
    assert_eq!((code(&o), out(&o).as_str()), (0, "3\n"), "{}", err(&o));
}

#[test]
fn a_popup_with_e_closes_even_when_its_command_fails() {
    let daemon = TestDaemon::start();
    let (_client, base) = session_running(&daemon, "s", "sleep 600");
    let id = popup(&daemon, base, &["-E", "sh", "-c", "exit 4"]);
    expect_gone(&daemon, &id);
    // The window can have another one now.
    let again = popup(&daemon, base, &["-E", "sleep", "600"]);
    expect_state(&daemon, &again, "popup");
}

#[test]
fn a_window_has_one_popup_and_close_takes_it_away() {
    let daemon = TestDaemon::start();
    let (_client, base) = session_running(&daemon, "s", "sleep 600");
    let id = popup(&daemon, base, &["sleep", "600"]);
    let message = fails(&daemon, &["popup", "-t", &base.to_string(), "sleep", "600"]);
    assert!(message.contains("has a popup"), "{message}");
    // The same command by name, as the key runs it.
    let o = command(daemon.socket(), Some(base), &["run", "popup.close"])
        .output()
        .unwrap();
    assert_eq!(code(&o), 0, "{}", err(&o));
    expect_gone(&daemon, &id);
    let none = command(daemon.socket(), Some(base), &["run", "popup.close"])
        .output()
        .unwrap();
    assert_ne!(code(&none), 0);
    assert!(err(&none).contains("no popup is open"), "{}", err(&none));
}

#[test]
fn a_popup_goes_with_its_window() {
    let daemon = TestDaemon::start();
    let _keeper = keeper(&daemon);
    let base = ok(
        &daemon,
        &["new-window", "-t", "keeper", "-d", "-P", "sleep", "600"],
    )
    .trim()
    .to_string();
    let id = popup(&daemon, base.parse().unwrap(), &["sleep", "600"]);
    expect_state(&daemon, &id, "popup");
    ok(&daemon, &["kill-pane", "-t", &base]);
    expect_gone(&daemon, &id);
    assert!(state_of(&daemon, &base).is_none());
}

/// A popup is hidden, not closed, when its client detaches: its program goes on.
#[test]
fn a_popup_stays_hidden_with_its_program_when_the_client_detaches() {
    let daemon = TestDaemon::start();
    let mut client = daemon
        .attach(
            AttachOptions::new()
                .size(100, 30)
                .named("s")
                .command(&["sleep", "600"]),
        )
        .expect("attach");
    let base = panes(&daemon)
        .into_iter()
        .find(|p| p.session == "s")
        .unwrap()
        .id;
    let id = popup(&daemon, base, &["sleep", "600"]);
    expect_state(&daemon, &id, "popup");
    client.detach();
    std::thread::sleep(std::time::Duration::from_millis(500));
    expect_state(&daemon, &id, "popup");
}

#[test]
fn bad_sizes_and_directories_are_refused_and_leave_no_popup() {
    let daemon = TestDaemon::start();
    let (_client, base) = session_running(&daemon, "s", "sleep 600");
    let b = base.to_string();
    for args in [
        vec!["popup", "-t", &b, "-w", "0", "sleep", "600"],
        vec!["popup", "-t", &b, "-h", "100%", "sleep", "600"],
        vec!["popup", "-t", &b, "-x", "left", "sleep", "600"],
    ] {
        let message = fails(&daemon, &args);
        assert!(message.contains("not a"), "{args:?}: {message}");
    }
    let message = fails(
        &daemon,
        &[
            "popup",
            "-t",
            &b,
            "-d",
            "/nonexistent-dir-for-test",
            "sleep",
            "600",
        ],
    );
    assert!(message.contains("no such directory"), "{message}");
    assert_eq!(panes(&daemon).len(), 1);
}

#[test]
fn a_command_that_works_on_the_layout_refuses_the_pane_of_a_popup() {
    let daemon = TestDaemon::start();
    let (_client, base) = session_running(&daemon, "s", "sleep 600");
    let id = popup(&daemon, base, &["sleep", "600"]);
    for args in [
        vec!["select-pane", "-t", &id],
        vec!["resize-pane", "-t", &id, "-x", "20"],
        vec!["split-window", "-t", &id, "sleep", "600"],
    ] {
        let message = fails(&daemon, &args);
        assert!(message.contains("is a popup"), "{args:?}: {message}");
    }
    // The focus of the window never left the pane under the popup, so it is there when the
    // popup closes.
    let rows = panes(&daemon);
    assert!(rows.iter().find(|p| p.id == base).unwrap().focus);
    assert!(!rows.iter().find(|p| p.id.to_string() == id).unwrap().focus);
    ok(
        &daemon,
        &["send-keys", "-t", &base.to_string(), "-l", "still-here"],
    );
    capture_until(&daemon, &base.to_string(), &[], |t| {
        t.contains("still-here")
    });
}
