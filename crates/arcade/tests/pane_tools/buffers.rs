//! The buffers: `list-buffers`, `show-buffer`, `set-buffer`, `delete-buffer` and `paste-buffer`,
//! the real commands against a daemon on a private socket.

use std::io::Write;
use std::process::Stdio;
use std::time::{Duration, Instant};

use arcade_testkit::TestDaemon;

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

fn stdin_of(daemon: &TestDaemon, args: &[&str], data: &[u8]) -> std::process::Output {
    let mut child = command(daemon.socket(), None, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(data).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn a_new_daemon_has_no_buffer_and_every_command_says_so() {
    let daemon = TestDaemon::start();
    assert_eq!(ok(&daemon, &["list-buffers"]), "");
    assert_eq!(ok(&daemon, &["list-buffers", "--json"]), "[]\n");
    assert!(fails(&daemon, &["show-buffer"]).contains("no buffer"));
    assert!(fails(&daemon, &["delete-buffer"]).contains("no buffer"));
    assert!(fails(&daemon, &["show-buffer", "-b", "nope"]).contains("no buffer called nope"));
}

#[test]
fn set_buffer_makes_a_buffer_and_list_and_show_give_it_back_newest_first() {
    let daemon = TestDaemon::start();
    ok(&daemon, &["set-buffer", "first one"]);
    ok(
        &daemon,
        &["set-buffer", "-b", "mine", "line\nbreak\tand tab"],
    );
    ok(&daemon, &["set-buffer", "Việt Nam"]);
    let list = ok(&daemon, &["list-buffers"]);
    assert_eq!(
        list,
        "buffer0001: 10 bytes: \"Việt Nam\"\n\
         mine: 18 bytes: \"line\\nbreak\\tand tab\"\n\
         buffer0000: 9 bytes: \"first one\"\n"
    );
    // Without a name, the newest; with one, that one, exactly as it was set.
    assert_eq!(ok(&daemon, &["show-buffer"]), "Việt Nam");
    assert_eq!(
        ok(&daemon, &["show-buffer", "-b", "mine"]),
        "line\nbreak\tand tab"
    );
    let json = ok(&daemon, &["list-buffers", "--json"]);
    assert!(
        json.starts_with("[{\"name\":\"buffer0001\",\"bytes\":10,"),
        "{json}"
    );
    assert!(json.contains("\"sample\":\"line\\\\nbreak"), "{json}");
}

#[test]
fn a_sample_in_the_list_stops_at_fifty_characters() {
    let daemon = TestDaemon::start();
    ok(&daemon, &["set-buffer", &"x".repeat(80)]);
    let list = ok(&daemon, &["list-buffers"]);
    assert_eq!(
        list,
        format!("buffer0000: 80 bytes: \"{}...\"\n", "x".repeat(50))
    );
}

#[test]
fn set_buffer_replaces_a_name_appends_with_a_and_reads_standard_input() {
    let daemon = TestDaemon::start();
    ok(&daemon, &["set-buffer", "-b", "n", "one"]);
    ok(&daemon, &["set-buffer", "-b", "n", "two"]);
    assert_eq!(ok(&daemon, &["show-buffer", "-b", "n"]), "two");
    assert_eq!(ok(&daemon, &["list-buffers"]).lines().count(), 1);
    ok(&daemon, &["set-buffer", "-a", "-b", "n", "+more"]);
    assert_eq!(ok(&daemon, &["show-buffer", "-b", "n"]), "two+more");
    let o = stdin_of(
        &daemon,
        &["set-buffer", "--stdin", "-b", "piped"],
        b"a\nb\n",
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(ok(&daemon, &["show-buffer", "-b", "piped"]), "a\nb\n");
    // Not UTF-8, and nothing to set.
    let o = stdin_of(&daemon, &["set-buffer", "--stdin"], &[0xff, 0xfe]);
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("UTF-8"), "{}", err(&o));
    assert!(fails(&daemon, &["set-buffer"]).contains("needs a text"));
    assert!(fails(&daemon, &["set-buffer", "a", "b"]).contains("one text"));
    assert!(
        fails(&daemon, &["set-buffer", "-a", "-b", "ghost", "x"])
            .contains("no buffer called ghost")
    );
    assert!(fails(&daemon, &["set-buffer", "-b", "", "x"]).contains("1 to 128"));
}

#[test]
fn delete_buffer_takes_the_newest_or_the_named_one() {
    let daemon = TestDaemon::start();
    ok(&daemon, &["set-buffer", "-b", "a", "1"]);
    ok(&daemon, &["set-buffer", "-b", "b", "2"]);
    ok(&daemon, &["set-buffer", "-b", "c", "3"]);
    ok(&daemon, &["delete-buffer", "-b", "b"]);
    assert!(fails(&daemon, &["delete-buffer", "-b", "b"]).contains("no buffer called b"));
    ok(&daemon, &["delete-buffer"]);
    let list = ok(&daemon, &["list-buffers"]);
    assert_eq!(list, "a: 1 bytes: \"1\"\n");
}

#[test]
fn at_most_fifty_buffers_are_kept_and_the_oldest_automatic_one_goes_first() {
    let daemon = TestDaemon::start();
    ok(&daemon, &["set-buffer", "-b", "keep", "named"]);
    for n in 0..60 {
        ok(&daemon, &["set-buffer", &format!("t{n}")]);
    }
    let list = ok(&daemon, &["list-buffers"]);
    let lines: Vec<&str> = list.lines().collect();
    assert_eq!(lines.len(), 50, "{list}");
    assert!(lines[0].starts_with("buffer0059: "), "{list}");
    assert!(lines[49].starts_with("keep: "), "{list}");
    assert!(lines[48].starts_with("buffer0011: "), "{list}");
    assert_eq!(ok(&daemon, &["show-buffer", "-b", "keep"]), "named");
}

#[test]
fn a_buffer_over_the_size_limit_is_refused_and_one_at_the_limit_is_kept() {
    let daemon = TestDaemon::start();
    let big = vec![b'a'; 4 * 1024 * 1024];
    let o = stdin_of(&daemon, &["set-buffer", "--stdin", "-b", "big"], &big);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(ok(&daemon, &["list-buffers"]).starts_with("big: 4194304 bytes: "));
    let o = stdin_of(
        &daemon,
        &["set-buffer", "--stdin", "-b", "bigger"],
        &[big, vec![b'a']].concat(),
    );
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("at most 4 MiB"), "{}", err(&o));
}

#[test]
fn paste_buffer_types_the_text_with_return_for_each_line_break() {
    let daemon = TestDaemon::start();
    let (_c, pane) = hex_pane(&daemon, "h", "true");
    let id = pane.to_string();
    ok(&daemon, &["set-buffer", "hi\nthere"]);
    ok(&daemon, &["paste-buffer", "-t", &id]);
    expect_hex(&daemon, pane, "68 69 0d 74 68 65 72 65");
    // The buffer stays.
    assert_eq!(ok(&daemon, &["show-buffer"]), "hi\nthere");
}

#[test]
fn paste_buffer_r_keeps_the_line_breaks_and_d_deletes_the_buffer_after() {
    let daemon = TestDaemon::start();
    let (_c, pane) = hex_pane(&daemon, "h", "true");
    let id = pane.to_string();
    ok(&daemon, &["set-buffer", "-b", "x", "a\nb"]);
    ok(&daemon, &["paste-buffer", "-r", "-d", "-b", "x", "-t", &id]);
    expect_hex(&daemon, pane, "61 0a 62");
    assert!(fails(&daemon, &["show-buffer", "-b", "x"]).contains("no buffer called x"));
}

#[test]
fn paste_buffer_p_wraps_the_text_only_when_the_program_asked_for_a_paste() {
    let daemon = TestDaemon::start();
    let (_plain_client, plain) = hex_pane(&daemon, "plain", "true");
    let (_asking_client, asking) = hex_pane(&daemon, "asking", "printf '\\033[?2004h'");
    ok(&daemon, &["set-buffer", "a\nb"]);
    ok(&daemon, &["paste-buffer", "-p", "-t", &plain.to_string()]);
    expect_hex(&daemon, plain, "61 0a 62");
    ok(&daemon, &["paste-buffer", "-p", "-t", &asking.to_string()]);
    expect_hex(
        &daemon,
        asking,
        "1b 5b 32 30 30 7e 61 0a 62 1b 5b 32 30 31 7e",
    );
}

#[test]
fn paste_buffer_says_when_there_is_no_buffer_no_pane_or_no_program_to_type_into() {
    let daemon = TestDaemon::start();
    let (_c, pane) = hex_pane(&daemon, "h", "true");
    let id = pane.to_string();
    assert!(fails(&daemon, &["paste-buffer", "-t", &id]).contains("no buffer"));
    ok(&daemon, &["set-buffer", "x"]);
    assert!(fails(&daemon, &["paste-buffer", "-t", "999999"]).contains("no such pane"));
    assert!(
        fails(&daemon, &["paste-buffer", "-b", "ghost", "-t", &id])
            .contains("no buffer called ghost")
    );
}

/// A buffer larger than the pane's input queue reaches a slow reader whole: it is given at the
/// pace the program reads, as `send-keys` is.
#[test]
fn a_buffer_of_two_megabytes_pasted_to_a_slow_reader_arrives_whole() {
    let daemon = TestDaemon::start();
    let out_file = daemon.dir().join("pasted");
    let script = format!(
        "stty raw -echo; sleep 1; head -c 2097152 > {}; echo finished; sleep 60",
        out_file.display()
    );
    let (_c, pane) = session_running(&daemon, "paste", &script);
    let payload: String = (0..2 * 1024 * 1024 / 8)
        .map(|n| format!("{:07}\n", n % 10_000_000))
        .collect();
    let o = stdin_of(
        &daemon,
        &["set-buffer", "--stdin", "-b", "big"],
        payload.as_bytes(),
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let id = pane.to_string();
    let o = run(
        &daemon,
        None,
        &["paste-buffer", "-r", "-b", "big", "-t", &id],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    capture_until(&daemon, &id, &[], |t| t.contains("finished"));
    let got = std::fs::read(&out_file).unwrap();
    assert_eq!(got.len(), payload.len());
    assert!(got == payload.as_bytes(), "bytes changed or lost");
}

/// A buffer pasted into the pane the person is looking at, whose program does not read, must not
/// stop the person's own keyboard.
#[test]
fn a_large_paste_does_not_stop_the_keyboard_of_the_person_looking_at_the_pane() {
    let daemon = TestDaemon::start();
    let (mut client, pane) = session_running(&daemon, "frz", "stty raw -echo; sleep 30");
    let payload = "x".repeat(600 * 1024);
    let o = stdin_of(
        &daemon,
        &["set-buffer", "--stdin", "-b", "big"],
        payload.as_bytes(),
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = run(
        &daemon,
        None,
        &["paste-buffer", "-r", "-b", "big", "-t", &pane.to_string()],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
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
    assert_eq!(count, 2, "the person's keys were not read after the paste");
}
