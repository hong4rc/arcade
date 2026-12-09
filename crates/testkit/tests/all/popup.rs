//! A popup (`arcade popup`): drawn over the window with a frame, it takes the keys and the mouse,
//! follows the size of the window, and goes when closed with the prefix and `P`.

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT};

const PREFIX: &[u8] = b"\x1b[109;5u";

fn client_with_shell(daemon: &TestDaemon) -> TestClient {
    let mut client = daemon
        .attach(AttachOptions::new().size(101, 31))
        .expect("attach");
    client.wait_for_prompt().unwrap();
    client
}

fn open(daemon: &TestDaemon, client: &mut TestClient, extra: &[&str], words: &[&str]) -> u64 {
    let pane = client.focused_pane_id();
    let target = format!("target={pane}");
    let mut args = vec![target.as_str()];
    args.extend_from_slice(extra);
    args.push("--");
    args.extend_from_slice(words);
    let (ok, text) = daemon.command("script.popup", &args).unwrap();
    assert!(ok, "{text}");
    text.trim().parse().unwrap()
}

fn framed(client: &mut TestClient) -> bool {
    let rows = client.region(25, 7, 50, 15);
    rows.first().is_some_and(|r| r.starts_with('┌'))
        && rows.last().is_some_and(|r| r.starts_with('└'))
}

#[test]
fn a_popup_is_drawn_in_the_middle_with_a_frame_and_a_title_and_closes_with_prefix_p() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    assert!(!framed(&mut client));
    open(&daemon, &mut client, &["title=reader"], &["cat"]);
    assert!(
        client.wait_until(WAIT, framed),
        "no frame:\n{}",
        client.screen_text()
    );
    let top = client.region(25, 7, 50, 1).remove(0);
    assert!(top.starts_with("┌ reader ─"), "{top}");
    assert!(top.ends_with('┐'), "{top}");
    // What is typed goes to the program in the popup, drawn inside the frame.
    client.type_line("hello-popup");
    client.wait_for_text("hello-popup").unwrap();
    let inside = client.region(26, 8, 48, 13);
    assert!(
        inside.iter().any(|r| r.contains("hello-popup")),
        "{inside:?}"
    );
    // The shell under it did not get the line.
    client.send(PREFIX);
    client.send(b"P");
    assert!(
        client.wait_until(WAIT, |c| !framed(c)),
        "the frame stayed:\n{}",
        client.screen_text()
    );
    assert!(
        !client.screen_text().contains("hello-popup"),
        "{}",
        client.screen_text()
    );
    // The shell takes the keys again.
    client.type_line("echo shell-again");
    client.wait_for_row("shell-again").unwrap();
}

#[test]
fn a_popup_follows_the_size_of_the_window() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    let id = open(&daemon, &mut client, &[], &["cat"]);
    assert!(client.wait_until(WAIT, framed));
    let size_of = |daemon: &TestDaemon| {
        let (_, listing) = daemon.command("pane.list", &[]).unwrap();
        let row = listing
            .lines()
            .map(|l| l.split('\t').map(str::to_string).collect::<Vec<_>>())
            .find(|f| f[0] == id.to_string())
            .unwrap();
        (row[7].clone(), row[8].clone())
    };
    assert_eq!(size_of(&daemon), ("48".to_string(), "13".to_string()));
    client.resize(81, 25);
    // A window of 81 by 24: half is 40 by 12, less the frame.
    assert!(
        client.wait_until(WAIT, |_| size_of(&daemon)
            == ("38".to_string(), "10".to_string())),
        "{:?}",
        size_of(&daemon)
    );
}

#[test]
fn the_end_of_a_command_with_e_takes_the_frame_away() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    open(
        &daemon,
        &mut client,
        &["close=1"],
        &["sh", "-c", "sleep 1; exit 7"],
    );
    assert!(client.wait_until(WAIT, framed));
    assert!(
        client.wait_until(WAIT, |c| !framed(c)),
        "the frame stayed:\n{}",
        client.screen_text()
    );
}

#[test]
fn a_failed_command_leaves_the_popup_with_what_it_printed_until_a_key_is_typed() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    open(
        &daemon,
        &mut client,
        &[],
        &["sh", "-c", "echo left-behind; exit 1"],
    );
    assert!(client.wait_until(WAIT, framed));
    client
        .wait_for_text("Pane is dead (status 1")
        .unwrap_or_else(|_| {
            panic!("{}", client.screen_text());
        });
    assert!(framed(&mut client));
    // A key closes what stayed, as for any pane.
    client.send(b"x");
    assert!(
        client.wait_until(WAIT, |c| !framed(c)),
        "{}",
        client.screen_text()
    );
}

#[test]
fn a_pane_command_is_refused_while_a_popup_stands() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    open(&daemon, &mut client, &[], &["cat"]);
    assert!(client.wait_until(WAIT, framed));
    client.send(PREFIX);
    client.send(b"z");
    client.wait_for_text("a popup is open").unwrap_or_else(|e| {
        panic!("{e:?}\n{}", client.screen_text());
    });
    assert!(framed(&mut client));
}

#[test]
fn the_mouse_belongs_to_the_popup_a_click_outside_changes_nothing() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.split_right();
    let focus = client.focused_pane_id();
    open(
        &daemon,
        &mut client,
        &[],
        &[
            "sh",
            "-c",
            "stty raw -echo; printf '\\033[?1000h\\033[?1006h'; echo mouse-on; cat -v",
        ],
    );
    assert!(client.wait_until(WAIT, framed));
    client.wait_for_text("mouse-on").unwrap();
    // A press in the popup is reported to its program, with the place inside the pane.
    client.send(b"\x1b[<0;40;12M");
    client.send(b"\x1b[<0;40;12m");
    client.wait_for_text("^[[<0;14;4M").unwrap_or_else(|e| {
        panic!("{e:?}\n{}", client.screen_text());
    });
    // A click on the other pane, outside the popup, does not move the focus.
    client.send(b"\x1b[<0;3;3M");
    client.send(b"\x1b[<0;3;3m");
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (_, listing) = daemon.command("pane.list", &[]).unwrap();
    let now: Vec<u64> = listing
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|f| f[11] == "1")
        .map(|f| f[0].parse().unwrap())
        .collect();
    assert_eq!(now, [focus]);
}

/// A paste far larger than the daemon will hold goes to the popup that takes the keys, and the
/// daemon stops reading the client while the program of the popup catches up, as it does for a
/// pane: the pane under the popup is not the one that decides.
#[test]
fn a_large_paste_into_a_popup_arrives_complete() {
    const SIZE: usize = 3 * 1024 * 1024;
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    let out = daemon.dir().join("popup-paste.bin");
    let script = format!(
        "stty raw -echo; printf 'armed\\r\\n'; sleep 2; head -c {SIZE} > {}; echo stored-$(wc -c < {} | tr -d ' '); sleep 60",
        out.display(),
        out.display()
    );
    open(&daemon, &mut client, &[], &["sh", "-c", &script]);
    client.wait_for_text("armed").unwrap();
    let mut line = "abc XYZ 0123 é€ 日本 \u{1f600}".to_string();
    while line.len() < 62 {
        line.push('.');
    }
    line.push_str("\r\n");
    let data: Vec<u8> = line.as_bytes().iter().copied().cycle().take(SIZE).collect();
    for chunk in data.chunks(16 * 1024) {
        client.send(chunk);
    }
    client.wait_for_text(&format!("stored-{SIZE}")).unwrap();
    assert!(
        std::fs::read(&out).unwrap() == data,
        "the pasted bytes arrived changed"
    );
}

/// The prefix and `.` (`popup.toggle`).
fn toggle(client: &mut TestClient) {
    client.send(PREFIX);
    client.send(b".");
}

fn wait_framed(client: &mut TestClient, wanted: bool) {
    assert!(
        client.wait_until(WAIT, |c| framed(c) == wanted),
        "the frame is {}:\n{}",
        if wanted { "not there" } else { "still there" },
        client.screen_text()
    );
}

fn inside_frame(client: &mut TestClient) -> String {
    client.region(26, 8, 48, 13).join("\n")
}

/// The prefix and `.` opens a shell in a popup; the same key hides it while what runs in it goes
/// on, the keys go back to the pane and the tab says a popup is hidden; again, and it is there as
/// it was, with what it printed while hidden.
#[test]
fn prefix_then_dot_opens_a_shell_that_hides_and_comes_back_with_its_program_gone_on() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    toggle(&mut client);
    wait_framed(&mut client, true);
    assert!(
        client.wait_until(WAIT, |c| inside_frame(c).contains('$')),
        "no shell in the popup:\n{}",
        client.screen_text()
    );
    client.type_line("sleep 1; echo bg-$((40+2))");
    toggle(&mut client);
    wait_framed(&mut client, false);
    assert!(
        client.wait_until(WAIT, |c| c.status_row().contains("[H]")),
        "{}",
        client.status_row()
    );
    // The pane under it takes the keys.
    client.type_line("echo under-$((1+1))");
    client.wait_for_row("under-2").unwrap();
    // The command in the hidden popup ends while it is hidden; nothing of it is drawn.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(
        !client.screen_text().contains("bg-42"),
        "{}",
        client.screen_text()
    );
    toggle(&mut client);
    wait_framed(&mut client, true);
    assert!(
        client.wait_until(WAIT, |c| inside_frame(c).contains("bg-42")),
        "what the popup printed while hidden is not there:\n{}",
        client.screen_text()
    );
    assert!(
        !inside_frame(&mut client).contains("under-2"),
        "{}",
        client.screen_text()
    );
    assert!(
        client.wait_until(WAIT, |c| !c.status_row().contains("[H]")),
        "{}",
        client.status_row()
    );
    // It takes the keys again, and the shell's exit closes it.
    client.type_line("exit");
    wait_framed(&mut client, false);
    assert!(!client.status_row().contains("[H]"));
}

/// A popup is hidden, not closed, when its client detaches: what runs in it goes on, and the next
/// client finds it hidden, ready to be shown.
#[test]
fn a_popup_is_hidden_when_its_client_detaches_and_found_again_after() {
    let daemon = TestDaemon::start();
    let mut client = daemon
        .attach(AttachOptions::new().size(101, 31).named("keep"))
        .expect("attach");
    client.wait_for_prompt().unwrap();
    toggle(&mut client);
    wait_framed(&mut client, true);
    assert!(client.wait_until(WAIT, |c| inside_frame(c).contains('$')));
    client.type_line("sleep 1; echo kept-$((3+4))");
    client.detach();
    drop(client);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let mut client = daemon
        .attach(AttachOptions::new().size(101, 31).existing(Some("keep")))
        .expect("attach");
    assert!(
        client.wait_until(WAIT, |c| c.status_row().contains("[H]")),
        "{}",
        client.status_row()
    );
    assert!(!framed(&mut client));
    toggle(&mut client);
    wait_framed(&mut client, true);
    assert!(
        client.wait_until(WAIT, |c| inside_frame(c).contains("kept-7")),
        "{}",
        client.screen_text()
    );
}

/// While a popup is hidden the pane commands work, and opening another popup over it is refused
/// with the way to show it.
#[test]
fn a_hidden_popup_leaves_the_pane_commands_alone_and_refuses_a_second_popup() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    toggle(&mut client);
    wait_framed(&mut client, true);
    toggle(&mut client);
    wait_framed(&mut client, false);
    client.send(PREFIX);
    client.send(b"z");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        !client.screen_text().contains("a popup is open"),
        "{}",
        client.screen_text()
    );
    let (ok, why) = daemon.command("popup.open", &["cat"]).unwrap();
    assert!(!ok);
    assert!(why.contains("hidden popup"), "{why}");
    // Closing it works while it is hidden, and the mark goes.
    let (ok, why) = daemon.command("popup.close", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(WAIT, |c| !c.status_row().contains("[H]")),
        "{}",
        client.status_row()
    );
}
