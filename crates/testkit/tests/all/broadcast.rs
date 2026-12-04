//! `window.broadcast`: what is typed into the focused pane goes to every pane of the window,
//! keys and pastes alike, until it is turned off. Read back from the screen a fake client shows.

use std::time::Duration;

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT};

fn run(daemon: &TestDaemon, name: &str) -> String {
    let (ok, output) = daemon.command(name, &[]).unwrap();
    assert!(ok, "{name}: {output}");
    output
}

/// Two panes side by side on a client of 101 by 31: the left one is columns 0 to 49, the
/// divider column 50, the right one (which has the focus) columns 51 to 100.
fn two_panes(daemon: &TestDaemon) -> TestClient {
    let mut client = daemon
        .attach(AttachOptions::new().size(101, 31))
        .expect("attach");
    client.wait_for_prompt().unwrap();
    run(daemon, "pane.split-right");
    assert!(client.wait_until(WAIT, |c| {
        c.region(51, 0, 50, 30).iter().any(|r| r.contains('$'))
    }));
    client
}

const LEFT: (u16, u16, u16, u16) = (0, 0, 50, 30);
const RIGHT: (u16, u16, u16, u16) = (51, 0, 50, 30);

fn shows(client: &mut TestClient, rect: (u16, u16, u16, u16), needle: &str) -> bool {
    let (x, y, w, h) = rect;
    client.region(x, y, w, h).iter().any(|r| r.contains(needle))
}

fn wait_in(client: &mut TestClient, rect: (u16, u16, u16, u16), needle: &str) {
    assert!(
        client.wait_until(WAIT, |c| shows(c, rect, needle)),
        "no {needle:?} in {rect:?}; the screen shows:\n{}",
        client.screen_text()
    );
}

/// Keys and a paste typed into the focused pane reach both panes while the broadcast is on;
/// the tab says so and the dividers change colour. Turned off, typing reaches only the focused
/// pane and the tab and dividers are as before.
#[test]
fn typing_reaches_every_pane_while_the_broadcast_is_on_and_only_the_focused_one_after() {
    let daemon = TestDaemon::start();
    let mut client = two_panes(&daemon);
    // The upper half of the divider is the left pane's side: the plain divider colour.
    let plain = client.style_at(2, 50);
    assert!(!client.status_row().contains("[B]"));

    let said = run(&daemon, "window.broadcast");
    assert!(said.contains("all 2 panes"), "{said}");
    assert!(
        client.wait_until(WAIT, |c| c.status_row().contains("[B]")),
        "{}",
        client.status_row()
    );
    let lit = client.style_at(2, 50);
    assert_ne!(lit, plain, "the dividers keep their colour");
    // The lower half is the focused pane's side and keeps the focus colour.
    assert_ne!(client.style_at(28, 50), lit);

    client.type_line("echo both-$((40+2))");
    wait_in(&mut client, RIGHT, "both-42");
    wait_in(&mut client, LEFT, "both-42");

    client.send(b"\x1b[200~echo pasted-$((1+1))\x1b[201~");
    client.send(b"\r");
    wait_in(&mut client, RIGHT, "pasted-2");
    wait_in(&mut client, LEFT, "pasted-2");

    let said = run(&daemon, "window.broadcast");
    assert!(said.contains("focused pane only"), "{said}");
    assert!(
        client.wait_until(WAIT, |c| !c.status_row().contains("[B]")),
        "{}",
        client.status_row()
    );
    assert_eq!(client.style_at(2, 50), plain);
    client.type_line("echo alone-$((1+2))");
    wait_in(&mut client, RIGHT, "alone-3");
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !shows(&mut client, LEFT, "alone"),
        "{}",
        client.screen_text()
    );
}

/// A pane in copy mode is left out: its keys would move the view, and the program behind it is
/// not looked at. Once it leaves copy mode it gets what is typed again.
#[test]
fn a_pane_in_copy_mode_does_not_get_what_is_broadcast() {
    let daemon = TestDaemon::start();
    let mut client = two_panes(&daemon);
    run(&daemon, "pane.focus-left");
    run(&daemon, "copy.enter");
    run(&daemon, "pane.focus-right");
    run(&daemon, "window.broadcast");

    client.type_line("echo skipped-$((3+4))");
    wait_in(&mut client, RIGHT, "skipped-7");
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !shows(&mut client, LEFT, "skipped"),
        "{}",
        client.screen_text()
    );

    run(&daemon, "pane.focus-left");
    run(&daemon, "copy.exit");
    run(&daemon, "pane.focus-right");
    client.type_line("echo back-$((4+4))");
    wait_in(&mut client, RIGHT, "back-8");
    wait_in(&mut client, LEFT, "back-8");
}

/// A key typed into a popup goes to the popup only, even over a window whose broadcast is on.
#[test]
fn a_popup_over_a_broadcast_window_keeps_its_keys() {
    let daemon = TestDaemon::start();
    let mut client = two_panes(&daemon);
    run(&daemon, "window.broadcast");
    let (ok, why) = daemon.command("popup.open", &["sh"]).unwrap();
    assert!(ok, "{why}");
    std::thread::sleep(Duration::from_millis(500));
    client.type_line("echo inpopup-$((5+5))");
    assert!(
        client.wait_until(WAIT, |c| c.screen_text().contains("inpopup-10")),
        "{}",
        client.screen_text()
    );
    client.type_line("exit");
    assert!(
        client.wait_until(WAIT, |c| !c.screen_text().contains("inpopup")),
        "{}",
        client.screen_text()
    );
}
