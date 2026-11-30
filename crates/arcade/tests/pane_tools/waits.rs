//! `arcade wait-for` and `arcade wait`, the real commands, against a daemon in the test's own
//! process, and what they must never do: leak a registration, hang, burn the processor, or take
//! more than a bounded amount of the daemon.

use std::time::{Duration, Instant};

use arcade_proto::{ClientMessage, ServerMessage};
use arcade_testkit::{TestClient, TestDaemon, WAIT};

use crate::common::*;

fn waiting(daemon: &TestDaemon, pane: u64, args: &[&str]) -> Background {
    let id = pane.to_string();
    let mut all = vec!["wait", "-t", &id, "--ready"];
    all.extend_from_slice(args);
    let background = background(daemon, None, &all);
    background.wait_ready();
    background
}

fn send(daemon: &TestDaemon, pane: u64, args: &[&str]) {
    let mut all = vec!["send-keys", "-t"];
    let id = pane.to_string();
    all.push(&id);
    all.extend_from_slice(args);
    let o = run(daemon, None, &all);
    assert_eq!(code(&o), 0, "{}", err(&o));
}

fn channel(daemon: &TestDaemon, flag: Option<&str>, name: &str) -> std::process::Output {
    let mut args = vec!["wait-for"];
    args.extend(flag);
    args.push(name);
    run(daemon, None, &args)
}

#[test]
fn a_channel_is_waited_for_and_signalled_in_either_order_as_in_tmux() {
    let daemon = TestDaemon::start();
    // Wait first, signal after: every waiter goes.
    let first = background(&daemon, None, &["wait-for", "done"]);
    let second = background(&daemon, None, &["wait-for", "done"]);
    expect_channel_waits(&daemon, 2);
    assert_eq!(code(&channel(&daemon, Some("-S"), "done")), 0);
    assert_eq!(first.finish().0, 0);
    assert_eq!(second.finish().0, 0);
    expect_no_waits(&daemon);
    // Signal first, wait after: the wait goes through at once, once.
    assert_eq!(code(&channel(&daemon, Some("-S"), "early")), 0);
    assert_eq!(code(&channel(&daemon, None, "early")), 0);
    let again = background(&daemon, None, &["wait-for", "early"]);
    expect_channel_waits(&daemon, 1);
    again.kill();
    expect_no_waits(&daemon);
}

#[test]
fn a_lock_goes_to_one_script_at_a_time_and_to_the_one_that_waited_longest() {
    let daemon = TestDaemon::start();
    assert_eq!(code(&channel(&daemon, Some("-L"), "lock")), 0);
    let second = background(&daemon, None, &["wait-for", "-L", "lock"]);
    expect_channel_waits(&daemon, 1);
    assert!(second.line_within(Duration::from_millis(300)).is_none());
    assert_eq!(code(&channel(&daemon, Some("-U"), "lock")), 0);
    assert_eq!(second.finish().0, 0, "the lock went to the waiting script");
    // It is locked again, by the second one: letting go once more works, a third time is an error.
    assert_eq!(code(&channel(&daemon, Some("-U"), "lock")), 0);
    let o = channel(&daemon, Some("-U"), "lock");
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("not locked"), "{}", err(&o));
    expect_no_waits(&daemon);
}

#[test]
fn a_channel_has_limits_on_its_name_and_on_how_many_exist() {
    let daemon = TestDaemon::start();
    let o = channel(&daemon, Some("-S"), &"x".repeat(200));
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("at most"), "{}", err(&o));
    for n in 0..256 {
        assert_eq!(code(&channel(&daemon, Some("-S"), &format!("c{n}"))), 0);
    }
    let o = channel(&daemon, Some("-S"), "one-more");
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("too many channels"), "{}", err(&o));
    // Waiting on each frees it.
    for n in 0..256 {
        assert_eq!(code(&channel(&daemon, None, &format!("c{n}"))), 0);
    }
    expect_no_waits(&daemon);
}

#[test]
fn output_waits_for_a_line_printed_after_it_began_and_prints_that_line() {
    let daemon = TestDaemon::start();
    let (_c, pane) = asking_session(&daemon, "ask");
    // An answer that is already on the screen is not an answer to a question not yet asked.
    send(&daemon, pane, &["-l", "hello"]);
    send(&daemon, pane, &["Enter"]);
    capture_until(&daemon, &pane.to_string(), &[], |t| {
        t.contains("answer: HELLO")
    });
    let old = waiting(
        &daemon,
        pane,
        &["--output", "answer: HELLO", "--timeout", "700ms"],
    );
    let (exit, lines, errors) = old.finish();
    assert_eq!(exit, 124, "{lines:?} {errors:?}");
    assert!(lines.is_empty(), "old output matched: {lines:?}");
    assert!(errors.iter().any(|l| l.contains("timed out")), "{errors:?}");
    // The new one is found.
    let new = waiting(&daemon, pane, &["--output", "answer: (WORLD)"]);
    send(&daemon, pane, &["-l", "world"]);
    send(&daemon, pane, &["Enter"]);
    let (exit, lines, _) = new.finish();
    assert_eq!(exit, 0);
    assert_eq!(lines, vec!["answer: WORLD".to_string()]);
    expect_no_waits(&daemon);
}

#[test]
fn output_does_not_miss_a_line_among_ten_thousand_that_come_at_once() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(
        &daemon,
        "fast",
        "read x; seq 1 10000; echo \"\\033[31mred 7777 end\\033[0m\"; sleep 60",
    );
    let colour = waiting(&daemon, pane, &["--output", "^red 7777 end$"]);
    let middle = waiting(&daemon, pane, &["--output", "^5000$"]);
    let last = waiting(&daemon, pane, &["--output", "^10000$"]);
    send(&daemon, pane, &["Enter"]);
    for (w, expected) in [(colour, "red 7777 end"), (middle, "5000"), (last, "10000")] {
        let (exit, lines, errors) = w.finish();
        assert_eq!((exit, lines), (0, vec![expected.to_string()]), "{errors:?}");
    }
    expect_no_waits(&daemon);
}

#[test]
fn follow_prints_every_matching_line_until_the_wait_is_ended() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "follow", "read x; seq 1 3000; sleep 60");
    let follow = waiting(
        &daemon,
        pane,
        &["--output", "^[0-9]*7$", "--follow", "--timeout", "4s"],
    );
    send(&daemon, pane, &["Enter"]);
    let mut seen = Vec::new();
    while let Some(line) = follow.line() {
        seen.push(line);
        if seen.last().is_some_and(|l| l == "2997") {
            break;
        }
    }
    let expected: Vec<String> = (1..=3000)
        .filter(|n| n % 10 == 7)
        .map(|n| n.to_string())
        .collect();
    assert_eq!(seen, expected);
    // Nothing more comes: it ends by itself with the code of a time-out.
    let (exit, rest, _) = follow.finish();
    assert_eq!((exit, rest.len()), (124, 0));
    expect_no_waits(&daemon);
}

#[test]
fn screen_matches_what_is_shown_and_fresh_ignores_what_was_there_before() {
    let daemon = TestDaemon::start();
    let (_c, pane) = asking_session(&daemon, "screen");
    send(&daemon, pane, &["-l", "hello"]);
    send(&daemon, pane, &["Enter"]);
    capture_until(&daemon, &pane.to_string(), &[], |t| {
        t.contains("answer: HELLO")
    });
    let shown = waiting(&daemon, pane, &["--screen", "answer: HELLO"]);
    let (exit, lines, _) = shown.finish();
    assert_eq!((exit, lines), (0, vec!["answer: HELLO".to_string()]));
    let stale = waiting(
        &daemon,
        pane,
        &["--screen", "answer: HELLO", "--fresh", "--timeout", "700ms"],
    );
    assert_eq!(stale.finish().0, 124, "old content stopped a --fresh wait");
    let fresh = waiting(&daemon, pane, &["--screen", "answer: BYE", "--fresh"]);
    send(&daemon, pane, &["-l", "bye"]);
    send(&daemon, pane, &["Enter"]);
    let (exit, lines, _) = fresh.finish();
    assert_eq!((exit, lines), (0, vec!["answer: BYE".to_string()]));
    expect_no_waits(&daemon);
}

#[test]
fn notify_waits_for_a_notification_of_the_class_asked_and_says_what_it_was() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "note", "sleep 600");
    let errors = waiting(&daemon, pane, &["--notify", "error"]);
    let any = waiting(&daemon, pane, &["--notify"]);
    let raise = |class: &str, message: &str| {
        let o = run(
            &daemon,
            Some(pane),
            &[
                "notify",
                "--class",
                class,
                "--title",
                "T",
                "--message",
                message,
            ],
        );
        assert_eq!(code(&o), 0, "{}", err(&o));
    };
    raise("info", "first");
    let (exit, lines, _) = any.finish();
    assert_eq!((exit, lines), (0, vec!["info\tT: first".to_string()]));
    assert!(
        errors.line_within(Duration::from_millis(300)).is_none(),
        "an info woke a wait for errors"
    );
    raise("error", "second");
    let (exit, lines, _) = errors.finish();
    assert_eq!((exit, lines), (0, vec!["error\tT: second".to_string()]));
    let bad = run(&daemon, Some(pane), &["wait", "--notify", "loud"]);
    assert_ne!(code(&bad), 0);
    expect_no_waits(&daemon);
}

#[test]
fn idle_ends_when_the_pane_has_been_quiet_for_the_time_asked() {
    let daemon = TestDaemon::start();
    let (_c, pane) = asking_session(&daemon, "idle");
    let started = Instant::now();
    let idle = waiting(&daemon, pane, &["--idle", "600ms"]);
    send(&daemon, pane, &["-l", "x"]);
    send(&daemon, pane, &["Enter"]);
    let (exit, _, _) = idle.finish();
    assert_eq!(exit, 0);
    // The answer comes 0.2 s after the question, so the quiet starts after it.
    assert!(
        started.elapsed() >= Duration::from_millis(800),
        "{:?}",
        started.elapsed()
    );
    expect_no_waits(&daemon);
}

#[test]
fn exit_gives_the_code_of_the_program_and_a_closed_pane_ends_the_other_waits_with_its_own_code() {
    let daemon = TestDaemon::start();
    let _keep = keeper(&daemon);
    let (_c, pane) = session_running(&daemon, "gone", "read x; exit 7");
    let exit = waiting(&daemon, pane, &["--exit"]);
    let output = waiting(&daemon, pane, &["--output", "never printed"]);
    let screen = waiting(&daemon, pane, &["--screen", "never shown"]);
    send(&daemon, pane, &["Enter"]);
    let (code_exit, lines, _) = exit.finish();
    assert_eq!((code_exit, lines), (0, vec!["7".to_string()]));
    for w in [output, screen] {
        let (c, _, errors) = w.finish();
        assert_eq!(c, 3, "{errors:?}");
        assert!(
            errors.iter().any(|l| l.contains("pane closed")),
            "{errors:?}"
        );
    }
    expect_no_waits(&daemon);
}

#[test]
fn a_wait_that_is_stopped_killed_or_cut_off_leaves_nothing_in_the_daemon() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "leak", "sleep 600");
    let id = pane.to_string();
    for kind in [
        &["--output", "x"][..],
        &["--screen", "x"],
        &["--notify"],
        &["--idle", "1h"],
        &["--exit"],
    ] {
        let w = waiting(&daemon, pane, kind);
        w.interrupt();
        expect_no_waits(&daemon);
        let w = waiting(&daemon, pane, kind);
        w.kill();
        expect_no_waits(&daemon);
    }
    let w = background(&daemon, None, &["wait-for", "leak"]);
    expect_channel_waits(&daemon, 1);
    w.interrupt();
    expect_no_waits(&daemon);
    // A connection cut by a program that never says goodbye.
    let mut raw = TestClient::connect(daemon.socket()).unwrap();
    raw.send_message(&ClientMessage::Command {
        name: "wait.pane".to_string(),
        args: vec![
            format!("target={id}"),
            "cond=output".to_string(),
            "arg=x".to_string(),
        ],
    })
    .unwrap();
    drop(raw);
    expect_no_waits(&daemon);
}

#[test]
fn too_many_waits_are_refused_with_a_clear_error_and_free_their_places_when_they_end() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "limit", "sleep 600");
    let mut held = Vec::new();
    let mut refused = None;
    for n in 0..300 {
        let mut raw = TestClient::connect(daemon.socket()).unwrap();
        raw.send_message(&ClientMessage::Command {
            name: "wait.pane".to_string(),
            args: vec![
                format!("target={pane}"),
                "cond=output".to_string(),
                format!("arg=never{n}"),
            ],
        })
        .unwrap();
        let deadline = Instant::now() + WAIT;
        let mut answer = None;
        while answer.is_none() && Instant::now() < deadline {
            raw.read_more(Instant::now() + Duration::from_millis(100));
            answer = raw.messages.iter().find_map(|m| match m {
                ServerMessage::CommandResult { ok, output } => Some((*ok, output.clone())),
                _ => None,
            });
            if raw.output_messages > 0 {
                break;
            }
        }
        match answer {
            Some((false, why)) => {
                refused = Some((n, why));
                break;
            }
            _ => held.push(raw),
        }
    }
    let (n, why) = refused.expect("no limit");
    assert_eq!(n, 256, "the limit is 256 waits at once");
    assert!(why.contains("too many commands are waiting"), "{why}");
    drop(held);
    expect_no_waits(&daemon);
    let w = waiting(&daemon, pane, &["--exit"]);
    w.kill();
}

#[test]
fn patterns_that_are_too_long_too_large_or_wrong_are_refused_before_anything_is_held() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "regex", "sleep 600");
    let id = pane.to_string();
    for (pattern, message) in [
        ("(a{1000}){1000}", "too large"),
        ("(unclosed", "not valid"),
        ("", "empty"),
    ] {
        let o = run(&daemon, None, &["wait", "-t", &id, "--output", pattern]);
        assert_eq!(code(&o), 1, "{pattern}: {}", err(&o));
        assert!(err(&o).contains(message), "{pattern}: {}", err(&o));
    }
    let long = "a".repeat(5000);
    let o = run(&daemon, None, &["wait", "-t", &id, "--screen", &long]);
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("too long"), "{}", err(&o));
    // A pattern that is awful for a backtracking engine is fine here: the time is linear.
    let (_c2, bomb) = session_running(
        &daemon,
        "bomb",
        &format!(
            "read x; printf '%s\\n' {}; echo done-bomb; sleep 60",
            "a".repeat(3000)
        ),
    );
    let w = waiting(
        &daemon,
        bomb,
        &["--output", "^(a+)+$b", "--timeout", "1500ms"],
    );
    let w2 = waiting(&daemon, bomb, &["--output", "^done-bomb$"]);
    let started = Instant::now();
    send(&daemon, bomb, &["Enter"]);
    let (c2, lines2, _) = w2.finish();
    assert_eq!((c2, lines2), (0, vec!["done-bomb".to_string()]));
    assert_eq!(w.finish().0, 124);
    assert!(started.elapsed() < Duration::from_secs(4));
    expect_no_waits(&daemon);
}

#[test]
fn a_line_of_sixty_four_megabytes_without_a_break_does_not_stop_the_daemon_and_is_matched_once() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(
        &daemon,
        "long",
        "read x; head -c 67108864 /dev/zero | tr '\\0' 'a'; echo; echo after-the-line; sleep 60",
    );
    let head = waiting(&daemon, pane, &["--output", "^a{100}"]);
    let after = waiting(&daemon, pane, &["--output", "^after-the-line$"]);
    send(&daemon, pane, &["Enter"]);
    let (exit, lines, _) = head.finish();
    assert_eq!(exit, 0);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].len() <= 16 * 1024, "{}", lines[0].len());
    let (exit, lines, errors) = after.finish();
    assert_eq!(
        (exit, lines),
        (0, vec!["after-the-line".to_string()]),
        "{errors:?}"
    );
    expect_no_waits(&daemon);
}

#[test]
fn kill_server_ends_every_wait_with_the_code_that_says_the_daemon_went() {
    let mut daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "stop", "sleep 600");
    let on_pane = waiting(&daemon, pane, &["--output", "x"]);
    let on_channel = background(&daemon, None, &["wait-for", "never"]);
    expect_channel_waits(&daemon, 1);
    let o = run(&daemon, None, &["kill-server"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    for w in [on_pane, on_channel] {
        let (c, _, errors) = w.finish();
        assert_eq!(c, 4, "{errors:?}");
        assert!(errors.iter().any(|l| l.contains("daemon")), "{errors:?}");
    }
    daemon.wait_stopped(WAIT).unwrap();
}

#[test]
fn a_wait_costs_no_processor_while_nothing_happens() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "cpu", "sleep 600");
    let waits: Vec<Background> = [
        &["--output", "never"][..],
        &["--screen", "never"],
        &["--notify"],
        &["--exit"],
    ]
    .iter()
    .map(|kind| waiting(&daemon, pane, kind))
    .collect();
    std::thread::sleep(Duration::from_millis(300));
    let before = arcade_testkit::cpu_time();
    let children_before = children_cpu();
    std::thread::sleep(Duration::from_secs(3));
    let used = arcade_testkit::cpu_time() - before;
    for w in waits {
        w.kill();
    }
    let used_by_clients = children_cpu().saturating_sub(children_before);
    assert!(
        used < Duration::from_millis(60),
        "daemon used {used:?} in 3 s of waiting"
    );
    assert!(
        used_by_clients < Duration::from_millis(60),
        "the waiting commands used {used_by_clients:?}"
    );
}

fn children_cpu() -> Duration {
    // SAFETY: getrusage fills the struct we pass.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: as above; usage is a live local.
    unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut usage) };
    let of = |t: libc::timeval| Duration::new(t.tv_sec as u64, (t.tv_usec as u32) * 1000);
    of(usage.ru_utime) + of(usage.ru_stime)
}

#[test]
fn a_wait_started_in_the_background_then_a_send_does_not_miss_the_answer() {
    let daemon = TestDaemon::start();
    let (_c, pane) = asking_session(&daemon, "flow");
    // The answer comes 0.2 s after the question, but the wait is ready before the question goes.
    let answer = waiting(
        &daemon,
        pane,
        &["--output", "^answer: (.*)$", "--timeout", "5s"],
    );
    send(&daemon, pane, &["-l", "what is arcade"]);
    send(&daemon, pane, &["Enter"]);
    let (exit, lines, _) = answer.finish();
    assert_eq!(
        (exit, lines),
        (0, vec!["answer: WHAT IS ARCADE".to_string()])
    );
    expect_no_waits(&daemon);
}

#[test]
fn without_a_pane_to_name_a_wait_is_an_error_and_two_conditions_are_too() {
    let daemon = TestDaemon::start();
    let o = run(&daemon, None, &["wait", "--exit"]);
    assert_ne!(code(&o), 0);
    let (_c, pane) = session_running(&daemon, "args", "sleep 600");
    let id = pane.to_string();
    for args in [
        vec!["wait", "-t", &id],
        vec!["wait", "-t", &id, "--exit", "--idle", "1s"],
        vec!["wait", "-t", &id, "--exit", "--follow"],
        vec!["wait", "-t", &id, "--output", "x", "--fresh"],
        vec!["wait", "-t", &id, "--idle", "soon"],
        vec!["wait", "-t", "999999", "--exit"],
    ] {
        let o = run(&daemon, None, &args);
        assert_ne!(code(&o), 0, "{args:?}");
        assert!(!err(&o).is_empty(), "{args:?}");
    }
    expect_no_waits(&daemon);
}

/// The first output wait of a pane starts while a line is half printed: what finishes that line
/// is not a new line, and does not match.
#[test]
fn the_first_output_wait_does_not_match_the_end_of_a_line_begun_before_it() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(
        &daemon,
        "mid",
        "printf 'downloading... '; sleep 2; printf 'tail\\n'; sleep 60",
    );
    std::thread::sleep(Duration::from_millis(700));
    let o = run(
        &daemon,
        None,
        &[
            "wait",
            "-t",
            &pane.to_string(),
            "--output",
            "^tail$",
            "--timeout",
            "4s",
        ],
    );
    assert_eq!(
        code(&o),
        124,
        "matched the end of an old line: {:?} {:?}",
        out(&o),
        err(&o)
    );
}

/// A pane that closes while the thread that matches its lines is far behind (a slow pattern, a lot
/// of output) must not hold the daemon's loop: other commands go on answering through the close.
#[test]
fn closing_a_pane_whose_output_is_still_being_matched_does_not_stop_the_daemon() {
    let daemon = TestDaemon::start();
    let (_c, keeper) = session_running(&daemon, "keep", "sleep 600");
    let _ = keeper;
    let (_c2, pane) = session_running(
        &daemon,
        "busy",
        "read x; yes 'Việt Nam đẹp lắm, những cánh đồng lúa chín vàng rực rỡ dưới nắng chiều Việt Nam đẹp lắm' | head -c 16000000; sleep 0.5",
    );
    let id = pane.to_string();
    let wait = background(
        &daemon,
        None,
        &[
            "wait",
            "-t",
            &id,
            "--output",
            r"(?i)(\w+\s){1,12}[^a-z]{3}ZZZ$",
            "--timeout",
            "60s",
            "--ready",
        ],
    );
    wait.wait_ready();
    let o = run(&daemon, None, &["send-keys", "-t", &id, "Enter"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let began = Instant::now();
    let mut slowest = Duration::ZERO;
    while began.elapsed() < Duration::from_secs(12) {
        let before = Instant::now();
        let o = run(&daemon, None, &["list-panes"]);
        assert_eq!(code(&o), 0, "{}", err(&o));
        slowest = slowest.max(before.elapsed());
        std::thread::sleep(Duration::from_millis(20));
    }
    wait.kill();
    assert!(
        slowest < Duration::from_millis(1000),
        "a command waited {slowest:?} for the daemon"
    );
}

/// Twenty waits on the screen of a pane that draws without pause do not slow the daemon down for
/// the person using another pane: commands go on answering fast.
#[test]
fn many_screen_waits_on_a_pane_that_draws_all_the_time_do_not_slow_the_daemon() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(
        &daemon,
        "draw",
        "while :; do printf '\\033[H'; i=0; while [ $i -lt 24 ]; do printf 'line %d xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\\n' $i; i=$((i+1)); done; done",
    );
    let waits: Vec<Background> = (0..20)
        .map(|_| waiting(&daemon, pane, &["--screen", "never-appears"]))
        .collect();
    std::thread::sleep(Duration::from_millis(500));
    let began = Instant::now();
    let mut slowest = Duration::ZERO;
    while began.elapsed() < Duration::from_secs(4) {
        let before = Instant::now();
        let o = run(&daemon, None, &["list-panes"]);
        assert_eq!(code(&o), 0, "{}", err(&o));
        slowest = slowest.max(before.elapsed());
        std::thread::sleep(Duration::from_millis(20));
    }
    for w in waits {
        w.kill();
    }
    assert!(
        slowest < Duration::from_millis(250),
        "a command waited {slowest:?} for the daemon"
    );
}

/// When the thread that matches the lines of a pane cannot be started, the wait fails with exit
/// code 1 and says why, and the daemon is still there (it does not die of it), and a later wait
/// works.
#[test]
fn an_output_wait_whose_thread_cannot_start_fails_without_killing_the_daemon() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "thr", "sleep 600");
    let id = pane.to_string();
    std::fs::write(daemon.socket().with_extension("fault"), "tap-thread").unwrap();
    let o = run(
        &daemon,
        None,
        &["wait", "-t", &id, "--output", "x", "--timeout", "1s"],
    );
    assert_eq!(code(&o), 1, "{} {}", out(&o), err(&o));
    assert!(err(&o).contains("thread"), "{}", err(&o));
    let o = run(&daemon, None, &["list-panes"]);
    assert_eq!(code(&o), 0, "the daemon is gone: {}", err(&o));
    let o = run(
        &daemon,
        None,
        &["wait", "-t", &id, "--output", "x", "--timeout", "300ms"],
    );
    assert_eq!(code(&o), 124, "{} {}", out(&o), err(&o));
}
