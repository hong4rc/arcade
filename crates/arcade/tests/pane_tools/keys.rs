//! `arcade send-keys`, the real command, against a daemon in the test's own process.

use std::io::Write;
use std::process::Stdio;
use std::time::{Duration, Instant};

use arcade_testkit::{AttachOptions, TestDaemon, WAIT};

use crate::common::*;

fn send(daemon: &TestDaemon, pane: u64, args: &[&str]) -> std::process::Output {
    let mut all = vec!["send-keys", "-t"];
    let id = pane.to_string();
    all.push(&id);
    all.extend_from_slice(args);
    run(daemon, None, &all)
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn literal_text_reaches_cat_whole_with_vietnamese_wide_and_emoji_text() {
    let daemon = TestDaemon::start();
    let (_client, pane) = session_running(&daemon, "cat", "cat");
    let text = "Xin chào Việt Nam 世界 🎉 a\tb";
    let o = send(&daemon, pane, &["-l", text]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(send(&daemon, pane, &["Enter"]).status.success());
    let seen = capture_until(&daemon, &pane.to_string(), &[], |t| {
        t.matches("Xin chào Việt Nam 世界 🎉").count() >= 2
    });
    assert!(seen.contains("世界"), "{seen}");
}

#[test]
fn keys_arrive_as_the_bytes_a_real_key_makes_in_every_form_the_program_asks_for() {
    let daemon = TestDaemon::start();
    // Kitty flags 9: every key is reported as a sequence.
    let (mut client, pane) = hex_pane(&daemon, "kitty", "printf '\\033[>9u'");
    client.send(b"\r");
    client.send(b"\x03");
    // What real keys made, as the program saw it.
    let deadline = Instant::now() + WAIT;
    let real = loop {
        let seen = hex_seen(&daemon, pane);
        if seen.split_whitespace().count() >= 2 {
            break seen;
        }
        assert!(Instant::now() < deadline, "real keys never arrived");
        std::thread::sleep(Duration::from_millis(20));
    };
    let (_c2, pane2) = hex_pane(&daemon, "kitty-sent", "printf '\\033[>9u'");
    assert!(send(&daemon, pane2, &["Enter", "C-c"]).status.success());
    expect_hex(&daemon, pane2, &real);

    // Application cursor keys: Up is `ESC O A`, not `ESC [ A`.
    let (mut client, pane) = hex_pane(&daemon, "app", "printf '\\033[?1h'");
    client.send(b"\x1b[A");
    let deadline = Instant::now() + WAIT;
    let real = loop {
        let seen = hex_seen(&daemon, pane);
        if !seen.is_empty() {
            break seen;
        }
        assert!(Instant::now() < deadline, "real Up never arrived");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(real, hex(b"\x1bOA"));
    let (_c4, pane4) = hex_pane(&daemon, "app-sent", "printf '\\033[?1h'");
    assert!(send(&daemon, pane4, &["Up"]).status.success());
    expect_hex(&daemon, pane4, &hex(b"\x1bOA"));

    // No special mode: plain bytes.
    let (_c5, pane5) = hex_pane(&daemon, "plain", "true");
    assert!(
        send(
            &daemon,
            pane5,
            &["Up", "C-c", "Enter", "Escape", "Tab", "a"]
        )
        .status
        .success()
    );
    expect_hex(&daemon, pane5, &hex(b"\x1b[A\x03\r\x1b\t\x61"));
}

#[test]
fn a_paste_is_wrapped_only_when_the_program_asked_for_it() {
    let daemon = TestDaemon::start();
    let (_c, plain) = hex_pane(&daemon, "p-plain", "true");
    assert!(send(&daemon, plain, &["--paste", "a\nb"]).status.success());
    expect_hex(&daemon, plain, &hex(b"a\nb"));
    let (_c2, bracketed) = hex_pane(&daemon, "p-bracketed", "printf '\\033[?2004h'");
    assert!(
        send(&daemon, bracketed, &["--paste", "a\nb"])
            .status
            .success()
    );
    expect_hex(&daemon, bracketed, &hex(b"\x1b[200~a\nb\x1b[201~"));
    // A text that holds the end marker cannot close the paste early.
    let (_c3, hostile) = hex_pane(&daemon, "p-hostile", "printf '\\033[?2004h'");
    assert!(
        send(&daemon, hostile, &["--paste", "x\x1b[201~y"])
            .status
            .success()
    );
    expect_hex(&daemon, hostile, &hex(b"\x1b[200~xy\x1b[201~"));
}

#[test]
fn a_bad_key_name_is_an_error_and_nothing_at_all_is_sent() {
    let daemon = TestDaemon::start();
    let (_c, pane) = hex_pane(&daemon, "bad", "true");
    let o = send(&daemon, pane, &["a", "C-Foo", "b"]);
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("C-Foo"), "{}", err(&o));
    // Something sent afterwards is the first thing the program sees.
    assert!(send(&daemon, pane, &["-l", "z"]).status.success());
    expect_hex(&daemon, pane, "7a");
    assert_ne!(code(&send(&daemon, pane, &["-H", "zz"])), 0);
    assert_ne!(code(&send(&daemon, pane, &[])), 0);
    assert_ne!(code(&send(&daemon, 999_999, &["a"])), 0);
}

#[test]
fn a_repeat_count_and_hex_bytes_are_sent_as_given() {
    let daemon = TestDaemon::start();
    let (_c, pane) = hex_pane(&daemon, "rep", "true");
    assert!(
        send(&daemon, pane, &["-N", "3", "a", "Enter"])
            .status
            .success()
    );
    assert!(
        send(&daemon, pane, &["-H", "1b", "5b", "41"])
            .status
            .success()
    );
    expect_hex(&daemon, pane, &hex(b"a\ra\ra\r\x1b[A"));
}

#[test]
fn a_pane_in_copy_mode_still_gets_the_keys() {
    let daemon = TestDaemon::start();
    let (_client, pane) = hex_pane(&daemon, "copy", "true");
    let (ok, why) = daemon.command_from(Some(pane), "copy.enter", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(send(&daemon, pane, &["-l", "k"]).status.success());
    expect_hex(&daemon, pane, "6b");
}

#[test]
fn capture_right_after_a_send_sees_everything_the_pane_received() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "now", "cat");
    for n in 0..20 {
        let word = format!("word{n}x");
        assert!(send(&daemon, pane, &["-l", &word]).status.success());
        assert!(send(&daemon, pane, &["Enter"]).status.success());
        // No waiting: the echo by the terminal is what was received, the answer of cat comes
        // later. The text is on the screen as soon as the daemon has read the pane.
        let o = run(
            &daemon,
            None,
            &["capture-pane", "-p", "-t", &pane.to_string()],
        );
        assert!(
            out(&o).contains(&word),
            "{word} not on screen:\n{}",
            out(&o)
        );
    }
}

#[test]
fn a_megabyte_to_a_slow_reader_is_all_delivered_and_the_daemon_stays_awake() {
    let daemon = TestDaemon::start();
    let out_file = daemon.dir().join("received");
    // A reader that waits a while before it reads anything.
    let script = format!(
        "stty raw -echo; sleep 1; head -c 1048576 > {}; echo finished; sleep 60",
        out_file.display()
    );
    let (_c, pane) = session_running(&daemon, "slow", &script);
    let payload: String = (0..1024 * 1024 / 8)
        .map(|n| format!("{:07}\n", n % 10_000_000))
        .collect();
    let mut child = command(
        daemon.socket(),
        Some(pane),
        &["send-keys", "-l", "--stdin", "-t", &pane.to_string()],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = payload.clone().into_bytes();
    let writer = std::thread::spawn(move || {
        stdin.write_all(&data).unwrap();
    });
    // While the send waits for the reader, the daemon still answers.
    let started = Instant::now();
    for _ in 0..5 {
        let o = run(&daemon, None, &["list-panes"]);
        assert_eq!(code(&o), 0);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "list-panes was slow"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    writer.join().unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(code(&result), 0, "{}", err(&result));
    capture_until(&daemon, &pane.to_string(), &[], |t| t.contains("finished"));
    let got = std::fs::read(&out_file).unwrap();
    assert_eq!(got.len(), payload.len());
    assert!(got == payload.as_bytes(), "bytes changed or lost");
}

#[test]
fn two_sends_at_the_same_time_are_not_mixed() {
    let daemon = TestDaemon::start();
    let out_file = daemon.dir().join("two");
    let size = 1_500_000usize;
    let script = format!(
        "stty raw -echo; sleep 1; head -c {} > {}; echo finished; sleep 60",
        size * 2,
        out_file.display()
    );
    let (_c, pane) = session_running(&daemon, "two", &script);
    let id = pane.to_string();
    let mut children = Vec::new();
    for letter in ["A", "B"] {
        let mut child = command(
            daemon.socket(),
            Some(pane),
            &["send-keys", "-l", "--stdin", "-t", &id],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let data = letter.repeat(size);
        std::thread::spawn(move || {
            let _ = stdin.write_all(data.as_bytes());
        });
        children.push(child);
    }
    for child in children {
        let o = child.wait_with_output().unwrap();
        assert_eq!(code(&o), 0, "{}", err(&o));
    }
    capture_until(&daemon, &id, &[], |t| t.contains("finished"));
    let got = std::fs::read(&out_file).unwrap();
    assert_eq!(got.len(), size * 2);
    let changes = got.windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!(changes, 1, "the two texts were mixed");
}

#[test]
fn a_program_that_draws_a_screen_can_be_driven_and_read() {
    let daemon = TestDaemon::start();
    let (_c, pane) = asking_session(&daemon, "tui");
    let id = pane.to_string();
    assert!(send(&daemon, pane, &["-l", "hello"]).status.success());
    assert!(send(&daemon, pane, &["Enter"]).status.success());
    capture_until(&daemon, &id, &[], |t| t.contains("answer: HELLO"));
    assert!(send(&daemon, pane, &["-l", "again"]).status.success());
    assert!(send(&daemon, pane, &["Enter"]).status.success());
    capture_until(&daemon, &id, &[], |t| t.contains("answer: AGAIN"));
}

#[test]
fn send_keys_without_a_target_outside_a_pane_is_an_error() {
    let daemon = TestDaemon::start();
    let o = run(&daemon, None, &["send-keys", "a"]);
    assert_ne!(code(&o), 0);
    assert!(!err(&o).is_empty());
    let _ = AttachOptions::new();
}

/// A script sends a large text to the pane the person is looking at, whose program does not
/// read yet. The person's own keyboard must still work: the prefix and a split.
#[test]
fn a_large_send_does_not_stop_the_keyboard_of_the_person_looking_at_the_pane() {
    let daemon = TestDaemon::start();
    let (mut client, pane) = session_running(&daemon, "frz", "stty raw -echo; sleep 30");
    let payload = "x".repeat(600 * 1024);
    let mut child = command(
        daemon.socket(),
        None,
        &["send-keys", "-l", "--stdin", "-t", &pane.to_string()],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(payload.as_bytes());
    });
    std::thread::sleep(Duration::from_millis(600));
    client.send(b"\x1b[109;5u");
    client.send(b"|");
    let started = Instant::now();
    let mut count = 0;
    while started.elapsed() < Duration::from_secs(4) {
        count = panes(&daemon).len();
        if count == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = writer.join();
    assert_eq!(
        count, 2,
        "the person's keys were not read while the send waited"
    );
}

/// A send that is killed while it waits for the program to read is dropped: what is left of it
/// is not written later.
#[test]
fn killing_a_waiting_send_drops_what_is_left_of_it() {
    let daemon = TestDaemon::start();
    let out_file = daemon.dir().join("killed");
    let script = format!(
        "stty raw -echo; sleep 2; (sleep 3; pkill -P $$ -x cat) & cat > {}; echo finished; sleep 60",
        out_file.display()
    );
    let (_c, pane) = session_running(&daemon, "kil", &script);
    let size = 1_500_000usize;
    let mut child = command(
        daemon.socket(),
        None,
        &["send-keys", "-l", "--stdin", "-t", &pane.to_string()],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all("y".repeat(size).as_bytes());
    });
    std::thread::sleep(Duration::from_millis(1000));
    let _ = child.kill();
    let _ = child.wait();
    let _ = writer.join();
    capture_until(&daemon, &pane.to_string(), &[], |t| t.contains("finished"));
    let got = std::fs::metadata(&out_file).map(|m| m.len()).unwrap_or(0);
    assert!(
        got < 1_000_000,
        "the rest of a killed send was written: {got} bytes"
    );
}
