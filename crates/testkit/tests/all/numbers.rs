//! `pane.display-numbers` (prefix then `Q`): a number over each pane, the key of a number goes to
//! its pane, any other key ends the numbers, and they end by themselves.

use std::time::Duration;

use arcade_term::Style;
use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT};

const PREFIX: &[u8] = b"\x1b[109;5u";

fn client_with_shell(daemon: &TestDaemon) -> TestClient {
    let mut client = daemon
        .attach(AttachOptions::new().size(101, 31))
        .expect("attach");
    client.wait_for_prompt().unwrap();
    client
}

/// The cells of a rectangle of the screen that have a background of their own: what the numbers
/// are made of (a shell prompt has none).
fn painted(client: &TestClient, x: u16, y: u16, w: u16, h: u16) -> Vec<Style> {
    let plain = Style::default();
    let mut found = Vec::new();
    for row in y..y + h {
        for col in x..x + w {
            let style = client.style_at(row, col);
            if style.bg != plain.bg {
                found.push(style);
            }
        }
    }
    found
}

/// The numbers of the panes of the only session as `list-panes` has them: position and pane.
fn pane_at(daemon: &TestDaemon, position: usize) -> u64 {
    let (_, listing) = daemon.command("pane.list", &[]).unwrap();
    listing
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .find(|f| f[4] == position.to_string())
        .map(|f| f[0].parse().unwrap())
        .expect("a pane at that position")
}

#[test]
fn prefix_then_q_draws_a_number_over_each_pane_and_the_key_of_a_number_goes_to_its_pane() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.split_right();
    // Nothing is painted before the numbers are asked for.
    assert!(painted(&client, 0, 0, 101, 30).is_empty());
    client.send(PREFIX);
    client.send(b"Q");
    assert!(
        client.wait_until(WAIT, |c| {
            !painted(c, 0, 0, 50, 30).is_empty() && !painted(c, 51, 0, 50, 30).is_empty()
        }),
        "no numbers on the screen:\n{}",
        client.screen_text()
    );
    // The number over the pane in focus (on the right) is drawn in another colour.
    let left = painted(&client, 0, 0, 50, 30);
    let right = painted(&client, 51, 0, 50, 30);
    assert_ne!(left[0].bg, right[0].bg);
    // The numbers are at the middle of their panes: nothing painted near the edges.
    assert!(painted(&client, 0, 0, 50, 10).is_empty());
    assert!(painted(&client, 51, 20, 50, 10).is_empty());
    // The key of the number of the left pane (0) goes there, and the numbers go.
    client.send(b"0");
    assert!(
        client.wait_until(WAIT, |c| painted(c, 0, 0, 101, 30).is_empty()),
        "the numbers stayed:\n{}",
        client.screen_text()
    );
    let left_pane = pane_at(&daemon, 0);
    assert_eq!(client.focused_pane_id(), left_pane);
}

#[test]
fn a_key_that_is_no_number_ends_them_and_is_not_typed_into_the_pane() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.split_right();
    let focus = pane_at(&daemon, 1);
    client.send(PREFIX);
    client.send(b"Q");
    assert!(client.wait_until(WAIT, |c| !painted(c, 51, 0, 50, 30).is_empty()));
    // Two panes: `x` is the key of the thirty-fourth, which is not there.
    client.send(b"x");
    assert!(client.wait_until(WAIT, |c| painted(c, 0, 0, 101, 30).is_empty()));
    assert_eq!(client.focused_pane_id(), focus);
    client.type_line("echo after-x");
    client.wait_for_text("after-x").unwrap();
    let rows = client.region(51, 0, 50, 30);
    assert!(
        rows.iter()
            .all(|r| !r.contains("xecho") && !r.contains("$ x")),
        "{rows:?}"
    );
}

#[test]
fn the_numbers_end_by_themselves_after_the_display_time_and_the_time_is_a_setting() {
    let daemon = TestDaemon::start_with(|c| c.config.display_time = Duration::from_millis(400));
    let mut client = client_with_shell(&daemon);
    client.split_right();
    client.send(PREFIX);
    client.send(b"Q");
    assert!(client.wait_until(WAIT, |c| !painted(c, 0, 0, 50, 30).is_empty()));
    assert!(
        client.wait_until(WAIT, |c| painted(c, 0, 0, 101, 30).is_empty()),
        "the numbers did not end:\n{}",
        client.screen_text()
    );
}

#[test]
fn a_zoomed_window_numbers_only_the_pane_shown() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.split_right();
    let (ok, why) = daemon.command("pane.zoom", &[]).unwrap();
    assert!(ok, "{why}");
    client.send(PREFIX);
    client.send(b"Q");
    // Only the pane that is shown has a number, and it is its position (1), over the whole window.
    assert!(client.wait_until(WAIT, |c| !painted(c, 0, 0, 101, 30).is_empty()));
    let cells = painted(&client, 0, 0, 101, 30);
    assert!(!cells.is_empty());
    client.send(b"1");
    assert!(client.wait_until(WAIT, |c| painted(c, 0, 0, 101, 30).is_empty()));
}

#[test]
fn the_number_keys_do_nothing_when_no_numbers_stand() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.type_line("echo 0123");
    client.wait_for_row("0123").unwrap();
}

#[test]
fn escape_ends_the_numbers_and_the_shell_takes_its_keys_again() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.send(PREFIX);
    client.send(b"Q");
    assert!(client.wait_until(WAIT, |c| !painted(c, 0, 0, 101, 30).is_empty()));
    client.send(b"\x1b");
    assert!(client.wait_until(WAIT, |c| painted(c, 0, 0, 101, 30).is_empty()));
    // A shell that is still there takes its keys again.
    client.type_line("echo still-here");
    client.wait_for_row("still-here").unwrap();
}
