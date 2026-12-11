//! `new-window`, `split-window`, `select-*`, `rename-*`, `kill-*`, `resize-pane`,
//! `list-sessions`, `list-windows` and `display-message`: the real commands against a daemon on a
//! private socket.

use arcade_testkit::TestDaemon;

use crate::common::*;

fn ok(daemon: &TestDaemon, pane: Option<u64>, args: &[&str]) -> String {
    let o = run(daemon, pane, args);
    assert_eq!(code(&o), 0, "{args:?}: {}", err(&o));
    out(&o)
}

fn fails(daemon: &TestDaemon, pane: Option<u64>, args: &[&str]) -> String {
    let o = run(daemon, pane, args);
    assert_ne!(code(&o), 0, "{args:?} worked: {}", out(&o));
    err(&o)
}

fn number(text: &str) -> u64 {
    text.trim().parse().unwrap_or_else(|_| panic!("{text:?}"))
}

fn windows(daemon: &TestDaemon, session: &str) -> Vec<Vec<String>> {
    ok(daemon, None, &["list-windows", "-t", session])
        .lines()
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect()
}

fn shown(daemon: &TestDaemon, session: &str) -> String {
    windows(daemon, session)
        .into_iter()
        .find(|w| w[4] == "*")
        .map(|w| w[1].clone())
        .unwrap_or_default()
}

#[test]
fn new_window_makes_a_window_prints_its_pane_and_shows_it_unless_asked_not_to() {
    let daemon = TestDaemon::start();
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    assert_eq!(shown(&daemon, "main"), "1");
    let made = number(&ok(
        &daemon,
        None,
        &[
            "new-window",
            "-t",
            "main",
            "-n",
            "build",
            "-P",
            "sh",
            "-c",
            "echo made-here; sleep 60",
        ],
    ));
    assert_ne!(made, first);
    assert_eq!(shown(&daemon, "main"), "2", "the new window is shown");
    let rows = windows(&daemon, "main");
    assert_eq!(rows[1][2], "build");
    assert_eq!(rows[1][3], "1");
    let text = capture_until(&daemon, &made.to_string(), &[], |t| t.contains("made-here"));
    assert!(text.contains("made-here"));
    // -d leaves the window shown as it is; no -P prints nothing.
    let o = ok(
        &daemon,
        None,
        &["new-window", "-t", "main", "-d", "sleep", "60"],
    );
    assert_eq!(o, "");
    assert_eq!(shown(&daemon, "main"), "2");
    assert_eq!(windows(&daemon, "main").len(), 3);
    // -F with -P: the format of display-message.
    let fmt = ok(
        &daemon,
        None,
        &[
            "new-window",
            "-t",
            "main",
            "-d",
            "-P",
            "-F",
            "{session}:{number}.{pane}|{size}",
            "sleep",
            "60",
        ],
    );
    assert!(fmt.starts_with("main:4."), "{fmt}");
    assert!(fmt.trim_end().ends_with("|100x29"), "{fmt}");
}

#[test]
fn new_window_starts_in_the_directory_given_and_refuses_one_that_is_not_there() {
    let daemon = TestDaemon::start();
    let (_c, _first) = session_running(&daemon, "main", "sleep 60");
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let made = number(&ok(
        &daemon,
        None,
        &[
            "new-window",
            "-t",
            "main",
            "-d",
            "-P",
            "-c",
            dir.to_str().unwrap(),
            "sleep",
            "60",
        ],
    ));
    let shown_dir = ok(
        &daemon,
        None,
        &[
            "display-message",
            "-p",
            "-t",
            &made.to_string(),
            "{directory}",
        ],
    );
    assert_eq!(shown_dir.trim_end(), dir.to_str().unwrap());
    let why = fails(
        &daemon,
        None,
        &["new-window", "-t", "main", "-c", "/no/such/dir"],
    );
    assert!(why.contains("no such directory"), "{why}");
}

#[test]
fn without_a_target_a_command_outside_a_pane_is_an_error_and_inside_one_it_acts_on_that_pane() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "main", "sleep 60");
    for args in [
        &["new-window"][..],
        &["split-window"],
        &["select-pane"],
        &["select-window"],
        &["kill-pane"],
        &["kill-window"],
        &["rename-window", "x"],
        &["rename-session", "x"],
        &["resize-pane", "-Z"],
        &["display-message", "-p", "{pane}"],
    ] {
        let why = fails(&daemon, None, args);
        assert!(
            why.contains("-t") || why.contains("pane"),
            "{args:?}: {why}"
        );
    }
    assert_eq!(windows(&daemon, "main").len(), 1, "nothing was done");
    let made = number(&ok(
        &daemon,
        Some(pane),
        &["new-window", "-d", "-P", "sleep", "60"],
    ));
    assert_eq!(windows(&daemon, "main").len(), 2);
    assert_ne!(made, pane);
    let me = ok(
        &daemon,
        Some(pane),
        &["display-message", "-p", "{pane} {session}"],
    );
    assert_eq!(me.trim_end(), format!("{pane} main"));
}

#[test]
fn a_command_run_from_another_session_does_not_move_the_screen_of_the_people_there() {
    let daemon = TestDaemon::start();
    let (_a, pane_a) = session_running(&daemon, "alpha", "sleep 60");
    let (_b, _pane_b) = session_running(&daemon, "beta", "sleep 60");
    ok(
        &daemon,
        Some(pane_a),
        &["new-window", "-t", "beta", "sleep", "60"],
    );
    assert_eq!(shown(&daemon, "alpha"), "1", "alpha was not touched");
    assert_eq!(shown(&daemon, "beta"), "2", "beta shows its new window");
    assert_eq!(windows(&daemon, "alpha").len(), 1);
}

#[test]
fn split_window_splits_sizes_and_keeps_the_focus_when_asked() {
    let daemon = TestDaemon::start();
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    let first_text = first.to_string();
    // Side by side, the new pane a third of the width.
    let second = number(&ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &first_text,
            "-h",
            "-l",
            "30%",
            "-P",
            "sleep",
            "60",
        ],
    ));
    let rows = panes(&daemon);
    assert_eq!(rows.len(), 2);
    let new = rows.iter().find(|r| r.id == second).unwrap();
    let old = rows.iter().find(|r| r.id == first).unwrap();
    assert!(new.focus && !old.focus, "the new pane has the focus");
    let width: u16 = new.size.split('x').next().unwrap().parse().unwrap();
    assert!((29..=31).contains(&width), "30% of 100: {}", new.size);
    // One above the other with -v and a size in cells; -d keeps the focus.
    let third = number(&ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &first_text,
            "-v",
            "-l",
            "5",
            "-d",
            "-P",
            "sleep",
            "60",
        ],
    ));
    let rows = panes(&daemon);
    let third_row = rows.iter().find(|r| r.id == third).unwrap();
    assert_eq!(
        third_row.size.split('x').nth(1),
        Some("5"),
        "{}",
        third_row.size
    );
    assert!(
        rows.iter().find(|r| r.id == second).unwrap().focus,
        "-d kept the focus"
    );
    // The default is one above the other (as tmux), and a size that cannot fit is an error that
    // makes no pane.
    let before = panes(&daemon).len();
    let why = fails(
        &daemon,
        None,
        &["split-window", "-t", &first_text, "-l", "500"],
    );
    assert!(why.contains("size"), "{why}");
    assert_eq!(panes(&daemon).len(), before);
    ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &second.to_string(),
            "-d",
            "sleep",
            "60",
        ],
    );
    assert_eq!(panes(&daemon).len(), before + 1);
}

#[test]
fn split_window_runs_a_command_in_the_pane_and_a_line_with_spaces_is_a_shell_line() {
    let daemon = TestDaemon::start();
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    let made = number(&ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &first.to_string(),
            "-P",
            "echo one; echo two; sleep 60",
        ],
    ));
    let text = capture_until(&daemon, &made.to_string(), &[], |t| t.contains("two"));
    assert!(text.contains("one") && text.contains("two"), "{text}");
}

#[test]
fn select_pane_and_select_window_choose_by_pane_number_and_by_session_and_window() {
    let daemon = TestDaemon::start();
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    let second = number(&ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &first.to_string(),
            "-h",
            "-P",
            "sleep",
            "60",
        ],
    ));
    ok(&daemon, None, &["select-pane", "-t", &first.to_string()]);
    assert!(panes(&daemon).iter().find(|r| r.id == first).unwrap().focus);
    ok(&daemon, None, &["select-pane", "-t", &format!("%{second}")]);
    assert!(
        panes(&daemon)
            .iter()
            .find(|r| r.id == second)
            .unwrap()
            .focus
    );
    ok(
        &daemon,
        None,
        &["new-window", "-t", "main", "-n", "two", "sleep", "60"],
    );
    assert_eq!(shown(&daemon, "main"), "2");
    ok(&daemon, None, &["select-window", "-t", "main:1"]);
    assert_eq!(shown(&daemon, "main"), "1");
    ok(&daemon, None, &["select-window", "-t", "main:two"]);
    assert_eq!(shown(&daemon, "main"), "2");
    // A bare number needs a session unless the command runs in a pane of it.
    let why = fails(&daemon, None, &["select-window", "-t", "1"]);
    assert!(why.contains("session"), "{why}");
    ok(&daemon, Some(first), &["select-window", "-t", "1"]);
    assert_eq!(shown(&daemon, "main"), "1");
    let why = fails(&daemon, None, &["select-window", "-t", "main:9"]);
    assert!(why.contains("no window"), "{why}");
}

#[test]
fn rename_and_kill_do_what_the_keys_do() {
    let daemon = TestDaemon::start();
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    ok(&daemon, None, &["rename-window", "-t", "main:", "front"]);
    assert_eq!(windows(&daemon, "main")[0][2], "front");
    ok(&daemon, None, &["rename-session", "-t", "main", "renamed"]);
    assert_eq!(windows(&daemon, "renamed").len(), 1);
    let why = fails(&daemon, None, &["list-windows", "-t", "main"]);
    assert!(why.contains("no such session"), "{why}");
    // Two more panes and a second window; kill one pane, then the window.
    let second = number(&ok(
        &daemon,
        None,
        &[
            "split-window",
            "-t",
            &first.to_string(),
            "-P",
            "sleep",
            "60",
        ],
    ));
    ok(
        &daemon,
        None,
        &["new-window", "-t", "renamed", "-n", "gone", "sleep", "60"],
    );
    ok(&daemon, None, &["kill-pane", "-t", &second.to_string()]);
    let deadline = std::time::Instant::now() + arcade_testkit::WAIT;
    while panes(&daemon).iter().any(|r| r.id == second) {
        assert!(std::time::Instant::now() < deadline, "the pane stayed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    ok(&daemon, None, &["kill-window", "-t", "renamed:gone"]);
    let deadline = std::time::Instant::now() + arcade_testkit::WAIT;
    while windows(&daemon, "renamed").len() != 1 {
        assert!(std::time::Instant::now() < deadline, "the window stayed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(windows(&daemon, "renamed")[0][2], "front");
    let why = fails(&daemon, None, &["rename-session", "-t", "renamed", ""]);
    assert!(why.contains("name"), "{why}");
}

#[test]
fn resize_pane_sets_a_size_moves_a_divider_and_zooms() {
    let daemon = TestDaemon::start();
    let (_c, first) = session_running(&daemon, "main", "sleep 60");
    let first_text = first.to_string();
    let second = number(&ok(
        &daemon,
        None,
        &["split-window", "-t", &first_text, "-h", "-P", "sleep", "60"],
    ));
    let width = |id: u64| -> u16 {
        panes(&daemon)
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .size
            .split('x')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    ok(
        &daemon,
        None,
        &["resize-pane", "-t", &first_text, "-x", "20"],
    );
    assert!((19..=21).contains(&width(first)), "{}", width(first));
    ok(
        &daemon,
        None,
        &["resize-pane", "-t", &second.to_string(), "-x", "30"],
    );
    assert!((29..=31).contains(&width(second)), "{}", width(second));
    let before = width(first);
    ok(
        &daemon,
        None,
        &["resize-pane", "-t", &first_text, "-R", "5"],
    );
    assert_eq!(width(first), before + 5);
    ok(
        &daemon,
        None,
        &["resize-pane", "-t", &first_text, "-L", "2"],
    );
    assert_eq!(width(first), before + 3);
    let why = fails(
        &daemon,
        None,
        &["resize-pane", "-t", &first_text, "-x", "1000"],
    );
    assert!(why.contains("too small"), "{why}");
    let why = fails(&daemon, None, &["resize-pane", "-t", &first_text]);
    assert!(why.contains("needs"), "{why}");
    // Zoom toggles: the zoomed pane fills the window inside its frame, then it goes back.
    ok(&daemon, None, &["resize-pane", "-t", &first_text, "-Z"]);
    assert_eq!(width(first), 98, "zoomed");
    ok(&daemon, None, &["resize-pane", "-t", &first_text, "-Z"]);
    assert!(width(first) < 100);
}

#[test]
fn list_sessions_and_list_windows_print_lines_and_json() {
    let daemon = TestDaemon::start();
    let (_a, _pa) = session_running(&daemon, "alpha", "sleep 60");
    let (_b, pb) = session_running(&daemon, "beta", "sleep 60");
    ok(
        &daemon,
        None,
        &["split-window", "-t", &pb.to_string(), "sleep", "60"],
    );
    ok(
        &daemon,
        None,
        &[
            "new-window",
            "-t",
            "beta",
            "-n",
            "tab \"two\"",
            "-d",
            "sleep",
            "60",
        ],
    );
    let text = ok(&daemon, None, &["list-sessions"]);
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(rows.len(), 2, "{text}");
    let beta = rows.iter().find(|r| r[0] == "beta").unwrap();
    assert_eq!(&beta[1..3], ["2", "3"], "{text}");
    assert_eq!(beta[3], "attached");
    let json = ok(&daemon, None, &["list-sessions", "--json"]);
    assert!(
        json.contains("{\"session\":\"beta\",") && json.contains("\"windows\":2,\"panes\":3"),
        "{json}"
    );
    assert!(
        json.starts_with('[') && json.trim_end().ends_with(']'),
        "{json}"
    );
    let all = ok(&daemon, None, &["list-windows"]);
    assert_eq!(all.lines().count(), 3, "{all}");
    let json = ok(&daemon, None, &["list-windows", "-t", "beta", "--json"]);
    assert!(json.contains("\"name\":\"tab \\\"two\\\"\""), "{json}");
    assert!(json.contains("\"panes\":2"), "{json}");
    assert!(
        json.contains("\"shown\":true") && json.contains("\"shown\":false"),
        "{json}"
    );
    assert_eq!(
        ok(&daemon, None, &["list-windows", "-t", "alpha"])
            .lines()
            .count(),
        1
    );
}

#[test]
fn display_message_fills_the_fields_and_keeps_the_text_around_an_empty_one() {
    let daemon = TestDaemon::start();
    let (_c, pane) = session_running(&daemon, "main", "printf '\\033]0;a title\\007'; sleep 60");
    let p = pane.to_string();
    let deadline = std::time::Instant::now() + arcade_testkit::WAIT;
    loop {
        let t = ok(
            &daemon,
            None,
            &["display-message", "-p", "-t", &p, "{title}"],
        );
        if t.trim_end() == "a title" {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "no title: {t:?}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let line = ok(
        &daemon,
        None,
        &[
            "display-message",
            "-p",
            "-t",
            &p,
            "{session}:{number} {name} [{pane}] {size} {program} {{x}}",
        ],
    );
    assert!(line.starts_with("main:1 "), "{line}");
    assert!(line.contains(&format!("[{pane}] 100x29 ")), "{line}");
    assert!(line.trim_end().ends_with("{x}"), "{line}");
    // No title: the text around the field stays.
    let (_d, quiet) = session_running(&daemon, "quiet", "sleep 60");
    let line = ok(
        &daemon,
        None,
        &[
            "display-message",
            "-p",
            "-t",
            &quiet.to_string(),
            "<{title}>",
        ],
    );
    assert_eq!(line, "<>\n");
    let why = fails(
        &daemon,
        None,
        &["display-message", "-p", "-t", &p, "{nope}"],
    );
    assert!(why.contains("{nope}"), "{why}");
    let why = fails(&daemon, None, &["display-message", "-t", &p, "{pane}"]);
    assert!(why.contains("-p"), "{why}");
}

fn env_with(extra: &[&str]) -> Vec<String> {
    let mut env = vec![
        "PATH=/usr/bin:/bin:/usr/sbin:/sbin".to_string(),
        "HOME=/tmp".to_string(),
        "LANG=en_US.UTF-8".to_string(),
    ];
    env.extend(extra.iter().map(|e| e.to_string()));
    env
}

fn attach_with_env(
    daemon: &TestDaemon,
    existing: bool,
    extra: &[&str],
) -> arcade_testkit::TestClient {
    let mut options = arcade_testkit::AttachOptions::new()
        .size(100, 30)
        .command(&["sh", "-c", "sleep 60"]);
    options = if existing {
        options.existing(Some("main"))
    } else {
        options.named("main")
    };
    options.env = Some(env_with(extra));
    daemon.attach(options).expect("attach")
}

#[test]
fn an_attach_hands_its_variables_to_the_panes_made_after_it_and_takes_away_the_ones_it_lacks() {
    let daemon = TestDaemon::start();
    let mut first = attach_with_env(
        &daemon,
        false,
        &["SSH_AUTH_SOCK=/one", "DISPLAY=:0", "KEEP=old"],
    );
    let pane = panes(&daemon)[0].id;
    let shows = "echo \"[$SSH_AUTH_SOCK][$DISPLAY][$KEEP]\"; sleep 60";
    let a = number(&ok(
        &daemon,
        None,
        &["new-window", "-t", "main", "-d", "-P", "sh", "-c", shows],
    ));
    let text = capture_until(&daemon, &a.to_string(), &[], |t| t.contains('['));
    assert!(text.contains("[/one][:0][old]"), "{text}");
    first.detach();
    // Attach again: another socket, no DISPLAY, and a variable that is not on the list.
    let _second = attach_with_env(&daemon, true, &["SSH_AUTH_SOCK=/two", "KEEP=new"]);
    let b = number(&ok(
        &daemon,
        None,
        &["new-window", "-t", "main", "-d", "-P", "sh", "-c", shows],
    ));
    let text = capture_until(&daemon, &b.to_string(), &[], |t| t.contains('['));
    assert!(
        text.contains("[/two][][old]"),
        "listed ones follow the client, others stay: {text}"
    );
    // The pane that was running does not change; a stale shell can ask for the new values.
    let early = capture_until(&daemon, &a.to_string(), &[], |t| t.contains('['));
    assert!(early.contains("[/one][:0][old]"), "{early}");
    let plain = ok(&daemon, Some(pane), &["show-environment"]);
    assert!(plain.contains("SSH_AUTH_SOCK=/two\n"), "{plain}");
    assert!(plain.contains("-DISPLAY\n"), "{plain}");
    let shell = ok(&daemon, Some(pane), &["show-environment", "-s"]);
    assert!(
        shell.contains("SSH_AUTH_SOCK='/two'; export SSH_AUTH_SOCK;\n"),
        "{shell}"
    );
    assert!(shell.contains("unset DISPLAY;\n"), "{shell}");
    assert!(!shell.contains("KEEP"), "{shell}");
    let why = fails(&daemon, None, &["show-environment"]);
    assert!(why.contains("-t"), "{why}");
    assert_eq!(
        ok(&daemon, None, &["show-environment", "-t", "main"]),
        plain
    );
}

#[test]
fn the_list_of_variables_is_the_one_the_configuration_gives() {
    let daemon =
        TestDaemon::start_with(|c| c.config.environment_update = vec!["MY_VAR".to_string()]);
    let _c = attach_with_env(&daemon, false, &["MY_VAR=1", "SSH_AUTH_SOCK=/one"]);
    let listed = ok(&daemon, None, &["show-environment", "-t", "main"]);
    assert_eq!(listed, "MY_VAR=1\n");
}

#[test]
fn a_window_command_accepts_the_number_of_a_pane_for_the_window_that_holds_it() {
    let daemon = TestDaemon::start();
    let (_c, _first) = session_running(&daemon, "main", "sleep 60");
    let made = number(&ok(
        &daemon,
        None,
        &[
            "new-window",
            "-t",
            "main",
            "-n",
            "old",
            "-d",
            "-P",
            "sleep",
            "60",
        ],
    ));
    let pct = format!("%{made}");
    // Outside any pane, with only the pane number kept from `new-window -P`.
    ok(&daemon, None, &["rename-window", "-t", &pct, "tests"]);
    assert_eq!(windows(&daemon, "main")[1][2], "tests");
    assert_eq!(shown(&daemon, "main"), "1");
    ok(&daemon, None, &["select-window", "-t", &pct]);
    assert_eq!(shown(&daemon, "main"), "2");
    ok(&daemon, None, &["kill-window", "-t", &pct]);
    let deadline = std::time::Instant::now() + arcade_testkit::WAIT;
    while windows(&daemon, "main").len() != 1 {
        assert!(std::time::Instant::now() < deadline, "the window stayed");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let why = fails(&daemon, None, &["rename-window", "-t", "%99999", "x"]);
    assert!(why.contains("no such pane"), "{why}");
    // A bare number stays a window number: it needs the session.
    let why = fails(
        &daemon,
        None,
        &["rename-window", "-t", &made.to_string(), "x"],
    );
    assert!(why.contains("session"), "{why}");
}

/// A command that acts on a session takes the same targets as tmux: a pane (`%<number>`, the
/// session that holds it) and `<session>:<window>` (the session before the colon).
#[test]
fn a_command_on_a_session_takes_a_pane_or_a_session_and_window_as_target() {
    let daemon = TestDaemon::start();
    let (_a, _first) = session_running(&daemon, "alpha", "sleep 60");
    let (_b, second) = session_running(&daemon, "beta", "sleep 60");
    let pane = format!("%{second}");
    let by_pane = ok(&daemon, None, &["list-windows", "-t", &pane]);
    assert_eq!(by_pane, ok(&daemon, None, &["list-windows", "-t", "beta"]));
    let by_window = ok(&daemon, None, &["list-windows", "-t", "beta:0"]);
    assert_eq!(by_window, by_pane);
    let named_window = ok(&daemon, None, &["list-windows", "-t", "beta:sleep"]);
    assert_eq!(named_window, by_pane);
    let env = ok(&daemon, None, &["show-environment", "-t", &pane]);
    assert_eq!(env, ok(&daemon, None, &["show-environment", "-t", "beta"]));
    let made = number(&ok(
        &daemon,
        None,
        &[
            "new-window",
            "-t",
            "beta:0",
            "-d",
            "-P",
            "sh",
            "-c",
            "sleep 60",
        ],
    ));
    assert_eq!(windows(&daemon, "beta").len(), 2);
    assert_eq!(windows(&daemon, "alpha").len(), 1);
    let _ = made;
    ok(&daemon, None, &["rename-session", "-t", &pane, "gamma"]);
    assert_eq!(windows(&daemon, "gamma").len(), 2);
    let why = fails(&daemon, None, &["list-windows", "-t", "%99999"]);
    assert!(why.contains("no such pane"), "{why}");
    let why = fails(&daemon, None, &["list-windows", "-t", "nothing:0"]);
    assert!(why.contains("no such session"), "{why}");
}
