//! `arcade list-panes` and `arcade capture-pane`, the real commands, run against a daemon in the
//! test's own process on a private socket.

use std::time::{Duration, Instant};

use arcade_testkit::{AttachOptions, Screened, TestDaemon, WAIT};

use crate::common::*;

#[test]
fn list_panes_prints_every_pane_of_every_session_with_the_numbers_notify_uses() {
    let daemon = TestDaemon::start();
    let (_a, first) = session_running(
        &daemon,
        "alpha",
        "printf '\\033]0;the title\\007'; sleep 30",
    );
    let (_b, second) = session_running(&daemon, "beta", "sleep 30");
    let rows = panes(&daemon);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let alpha = rows.iter().find(|r| r.session == "alpha").unwrap();
    let beta = rows.iter().find(|r| r.session == "beta").unwrap();
    assert_eq!((alpha.id, beta.id), (first, second));
    assert_eq!((alpha.position, beta.position), (0, 0));
    assert!(alpha.focus && beta.focus);
    assert_eq!(alpha.size, "100x29", "the status bar takes a row");
    // The pane tells its title once the program has printed it.
    let deadline = Instant::now() + WAIT;
    while panes(&daemon).iter().find(|r| r.id == first).unwrap().title != "the title" {
        assert!(Instant::now() < deadline, "no title");
        std::thread::sleep(Duration::from_millis(20));
    }
    // The number is the one `notify list` prints for the same pane.
    let o = run(
        &daemon,
        None,
        &[
            "notify",
            "--target",
            &second.to_string(),
            "--class",
            "input",
            "--strict",
        ],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let listed = out(&run(&daemon, None, &["notify", "list"]));
    assert!(
        listed.contains(&format!("pane {second} ")),
        "notify list: {listed}"
    );
    let json = out(&run(&daemon, None, &["list-panes", "--json"]));
    assert!(
        json.starts_with("[{\"pane\":") && json.trim_end().ends_with("}]"),
        "{json}"
    );
    assert!(
        json.contains(&format!("\"pane\":{second},\"session\":\"beta\"")),
        "{json}"
    );
    assert!(json.contains("\"title\":\"the title\""), "{json}");
    assert!(json.contains("\"focused\":true"), "{json}");
}

#[test]
fn list_panes_can_be_narrowed_to_a_session_or_a_window_and_may_find_nothing() {
    let daemon = TestDaemon::start();
    // No pane at all: nothing printed, success.
    let o = run(&daemon, None, &["list-panes"]);
    assert_eq!((code(&o), out(&o)), (0, String::new()), "{}", err(&o));
    let (_a, _) = session_running(&daemon, "alpha", "sleep 30");
    let (_b, _) = session_running(&daemon, "beta", "sleep 30");
    let only = out(&run(&daemon, None, &["list-panes", "-s", "beta"]));
    assert_eq!(only.lines().count(), 1, "{only}");
    assert!(only.contains("\tbeta\t"), "{only}");
    let o = run(&daemon, None, &["list-panes", "-s", "nobody"]);
    assert_eq!((code(&o), out(&o)), (0, String::new()));
    let rows = panes(&daemon);
    let alpha = rows.iter().find(|r| r.session == "alpha").unwrap();
    let by_number = out(&run(
        &daemon,
        None,
        &["list-panes", "-t", &format!("alpha:{}", alpha.window)],
    ));
    assert_eq!(by_number.lines().count(), 1, "{by_number}");
    let o = run(&daemon, None, &["list-panes", "-t", "alpha:99"]);
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("no window"), "{}", err(&o));
    let o = run(&daemon, None, &["list-panes", "--nonsense"]);
    assert_eq!(code(&o), 2, "{}", err(&o));
}

#[test]
fn capture_pane_reads_text_wide_characters_and_emoji_exactly_once() {
    let daemon = TestDaemon::start();
    let (_client, pane) = session_running(
        &daemon,
        "text",
        "printf 'Việt Nam\\n日本語 x\\n👍 ok\\ne\\314\\201a\\n'; sleep 30",
    );
    let text = capture_until(&daemon, &pane.to_string(), &[], |t| t.contains("ok"));
    assert_eq!(
        text,
        "Việt Nam\n日本語 x\n👍 ok\né a\n".replace("é a", "e\u{301}a")
    );
    // The same text through the other spellings of the target.
    let by_percent = out(&run(
        &daemon,
        None,
        &["capture-pane", "-p", "-t", &format!("%{pane}")],
    ));
    assert_eq!(by_percent, text);
}

#[test]
fn capture_pane_ranges_join_colours_and_the_alternate_screen() {
    let daemon = TestDaemon::start();
    let script = "seq 1 100; printf '\\033[31mred\\033[0m plain\\n'; \
                  printf '%0150d\\n' 7; printf 'normal-screen\\n'; \
                  printf '\\033[?1049h\\033[Halt-screen'; sleep 30";
    let (_client, pane) = session_running(&daemon, "range", script);
    let p = pane.to_string();
    capture_until(&daemon, &p, &[], |t| t.contains("alt-screen"));
    // Without -a the screen that shows is read; with it the one behind.
    let behind = out(&run(&daemon, None, &["capture-pane", "-p", "-t", &p, "-a"]));
    assert!(
        behind.contains("normal-screen") && !behind.contains("alt-screen"),
        "{behind}"
    );
    // Leave the alternate screen: now there is no other screen.
    let (_c2, plain) = session_running(&daemon, "plain", "seq 1 100; printf 'x'; sleep 30");
    let plain = plain.to_string();
    capture_until(&daemon, &plain, &[], |t| t.contains('x'));
    let o = run(&daemon, None, &["capture-pane", "-p", "-t", &plain, "-a"]);
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("alternate screen"), "{}", err(&o));
    // History: the whole scrollback, and a slice of it counted from the screen's first line.
    let all = out(&run(
        &daemon,
        None,
        &["capture-pane", "-p", "-t", &plain, "-S", "-"],
    ));
    let numbers: Vec<&str> = all.lines().take(100).collect();
    assert_eq!(numbers.first(), Some(&"1"));
    assert_eq!(numbers.last(), Some(&"100"));
    let rows: i64 = 29;
    let slice = out(&run(
        &daemon,
        None,
        &["capture-pane", "-p", "-t", &plain, "-S", "-5", "-E", "-1"],
    ));
    // The screen shows the last `rows` lines: the line `100 - rows + 2` is its first row, and
    // the line before it is line -1.
    let first_on_screen = 100 - (rows - 2);
    let expected: Vec<String> = (first_on_screen - 5..first_on_screen)
        .map(|n| n.to_string())
        .collect();
    assert_eq!(slice.lines().collect::<Vec<_>>(), expected, "{slice}");
    // A wrapped line: split in the pane, joined with -J.
    let (_c3, wrap) = session_running(
        &daemon,
        "wrap",
        "printf '%0150d\\n' 7; printf 'end'; sleep 30",
    );
    let wrap = wrap.to_string();
    capture_until(&daemon, &wrap, &[], |t| t.contains("end"));
    let split = out(&run(&daemon, None, &["capture-pane", "-p", "-t", &wrap]));
    assert_eq!(split.lines().count(), 3, "{split}");
    let joined = out(&run(
        &daemon,
        None,
        &["capture-pane", "-p", "-t", &wrap, "-J"],
    ));
    assert_eq!(joined.lines().count(), 2, "{joined}");
    assert_eq!(joined.lines().next().unwrap().len(), 150);
    // Colours: with -e the escape sequences are there, without it they are not.
    let (_c4, red) = session_running(
        &daemon,
        "red",
        "printf '\\033[31mred\\033[0m plain\\n'; sleep 30",
    );
    let red = red.to_string();
    let styled = capture_until(&daemon, &red, &["-e"], |t| t.contains("plain"));
    assert!(styled.contains("\x1b[0;31mred\x1b[0m plain"), "{styled:?}");
    let plain_text = out(&run(&daemon, None, &["capture-pane", "-p", "-t", &red]));
    assert_eq!(plain_text, "red plain\n");
}

#[test]
fn capture_pane_reads_a_hidden_window_and_a_session_nobody_is_attached_to() {
    let daemon = TestDaemon::start();
    let (mut client, pane) =
        session_running(&daemon, "work", "printf 'in the first window'; sleep 30");
    let first = pane.to_string();
    capture_until(&daemon, &first, &[], |t| t.contains("first window"));
    // A second window takes the screen: the first is hidden.
    let (ok, why) = daemon.command_from(Some(pane), "window.new", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(WAIT, |c| c.screen_text().contains('$')),
        "{}",
        client.screen_text()
    );
    let rows = panes(&daemon);
    assert_eq!(
        rows.iter().filter(|r| r.session == "work").count(),
        2,
        "{rows:?}"
    );
    let hidden = rows.iter().find(|r| r.id == pane).unwrap();
    let text = out(&run(
        &daemon,
        None,
        &[
            "capture-pane",
            "-p",
            "-t",
            &format!("work:{}", hidden.window),
        ],
    ));
    assert_eq!(text, "in the first window\n");
    // Nobody attached at all.
    client.detach();
    drop(client);
    std::thread::sleep(Duration::from_millis(200));
    let text = out(&run(&daemon, None, &["capture-pane", "-p", "-t", &first]));
    assert_eq!(text, "in the first window\n");
}

#[test]
fn a_pane_can_be_named_by_number_session_window_and_position_and_a_bad_name_is_an_error() {
    let daemon = TestDaemon::start();
    let (mut client, pane) = session_running(&daemon, "named", "printf 'left'; sleep 30");
    // Split to the right: the new pane has a shell and the focus.
    client.send(b"\x1b[109;5u");
    client.send(b"|");
    assert!(client.wait_until(WAIT, |c| c.screen_text().contains('│')));
    let rows = panes(&daemon);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let left = rows.iter().find(|r| r.id == pane).unwrap().clone();
    let right = rows.iter().find(|r| r.id != pane).unwrap().clone();
    assert_eq!((left.position, right.position), (0, 1));
    assert!(right.focus && !left.focus);
    let capture = |target: &str| {
        let o = run(&daemon, None, &["capture-pane", "-p", "-t", target]);
        (code(&o), out(&o), err(&o))
    };
    capture_until(&daemon, &pane.to_string(), &[], |t| t.contains("left"));
    let window = &left.window;
    // Number, %number, the pane in focus of the window, and each position.
    assert_eq!(capture(&pane.to_string()).1, "left\n");
    assert_eq!(capture(&format!("%{pane}")).1, "left\n");
    assert_eq!(capture(&format!("named:{window}.0")).1, "left\n");
    assert_eq!(
        capture(&format!("named:{window}.1")).1,
        capture(&format!("named:{window}")).1
    );
    assert_eq!(
        capture(&format!("named:{}", left.window_name)).1,
        capture(&format!("named:{window}")).1
    );
    assert_eq!(
        capture(&format!("named:{}.0", left.window_name)).1,
        "left\n"
    );
    // Errors: each says what is wrong, and nothing is read.
    for (target, words) in [
        ("999999", "no such pane"),
        ("%999999", "no such pane"),
        ("nosuch:1", "no window"),
        (
            &format!("named:{window}.7") as &str,
            "no pane at position 7",
        ),
        ("named:77", "no window"),
        ("named", "no such pane"),
        ("", "empty"),
    ] {
        let (status, _, why) = capture(target);
        assert_eq!(status, 1, "{target:?}: {why}");
        assert!(why.contains(words), "{target:?}: {why}");
    }
}

#[test]
fn without_a_target_the_pane_is_the_one_the_command_runs_in_and_outside_a_pane_it_is_an_error() {
    let daemon = TestDaemon::start();
    let (_client, pane) = session_running(&daemon, "self", "printf 'mine'; sleep 30");
    capture_until(&daemon, &pane.to_string(), &[], |t| t.contains("mine"));
    let o = run(&daemon, Some(pane), &["capture-pane", "-p"]);
    assert_eq!(
        (code(&o), out(&o)),
        (0, "mine\n".to_string()),
        "{}",
        err(&o)
    );
    // Outside every pane: no guess.
    let o = run(&daemon, None, &["capture-pane", "-p"]);
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("no pane to act on"), "{}", err(&o));
    // In a pane of another Arcade: also no guess (the pane number means nothing here).
    let o = command(daemon.socket(), Some(pane), &["capture-pane", "-p"])
        .env("ARCADE", "/somewhere/else")
        .output()
        .unwrap();
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("another Arcade"), "{}", err(&o));
}

#[test]
fn a_capture_larger_than_a_message_still_arrives_whole() {
    let daemon = TestDaemon::start();
    // 60,000 lines of 390 characters in a terminal 400 columns wide: the scrollback holds about
    // 19 MB, far more than the 8 MiB a message may hold.
    let _client = daemon
        .attach(AttachOptions::new().size(400, 30).named("big").command(&[
            "sh",
            "-c",
            "yes \"$(printf '%0390d' 7)\" | head -n 60000; echo done-big; sleep 30",
        ]))
        .unwrap();
    let pane = panes(&daemon)[0].id.to_string();
    capture_until(&daemon, &pane, &[], |t| t.contains("done-big"));
    let all = out(&run(
        &daemon,
        None,
        &["capture-pane", "-p", "-t", &pane, "-S", "-"],
    ));
    assert!(all.len() > 12 * 1024 * 1024, "only {} bytes", all.len());
    assert!(all.ends_with("done-big\n"));
}

#[test]
fn capture_pane_gives_the_text_tmux_gives_for_the_same_screen() {
    use std::process::Command;
    if Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("tmux is not installed: the comparison is skipped");
        return;
    }
    let script = "printf 'alpha\\nbeta  gamma\\n\\n  indented\\nViệt Nam: xin chào\\nwide: 世界 🎉\\ntrailing   \\n'; sleep 60";
    let socket = format!("arcade-compare-{}", std::process::id());
    let tmux = |args: &[&str]| {
        Command::new("tmux")
            .args(["-L", &socket, "-f", "/dev/null"])
            .args(args)
            .env_remove("TMUX")
            .output()
            .expect("run tmux")
    };
    let started = tmux(&[
        "new-session",
        "-d",
        "-x",
        "100",
        "-y",
        "29",
        "sh",
        "-c",
        script,
    ]);
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    let deadline = Instant::now() + WAIT;
    let theirs = loop {
        let o = tmux(&["capture-pane", "-p", "-t", "0"]);
        let text = String::from_utf8_lossy(&o.stdout).to_string();
        if text.contains("trailing") || Instant::now() > deadline {
            break text;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = tmux(&["kill-server"]);

    let daemon = TestDaemon::start();
    let (_client, pane) = session_running(&daemon, "cmp", script);
    let ours = capture_until(&daemon, &pane.to_string(), &[], |t| t.contains("trailing"));
    let trim = |text: &str| text.trim_end_matches('\n').to_string();
    assert_eq!(trim(&ours), trim(&theirs));
}

/// `capture-pane -a` while the program is in the middle of an escape sequence must not cut it:
/// either it waits for the sequence or it says so, and the screen the program draws is right.
#[test]
fn capture_a_never_cuts_a_sequence_the_program_has_half_written() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(
        &daemon,
        "alt",
        "printf 'primary-text\\n'; printf '\\033[?1049h'; printf 'X\\033[3'; sleep 2; printf '1mRED\\033[0m'; sleep 60",
    );
    let p = pane.to_string();
    std::thread::sleep(Duration::from_millis(800));
    let o = run(&daemon, None, &["capture-pane", "-p", "-a", "-t", &p]);
    assert!(
        code(&o) != 0 && err(&o).contains("middle of"),
        "the capture should say the program is in the middle of a sequence: {:?} {:?}",
        out(&o),
        err(&o)
    );
    let text = capture_until(&daemon, &p, &[], |t| t.contains("RED"));
    assert!(
        text.contains("XRED") && !text.contains("1mRED"),
        "the program's sequence was cut: {text:?}"
    );
}
