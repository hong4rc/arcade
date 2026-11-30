//! The list of buffers (prefix then `b`): the newest first with the start of the text, Enter
//! pastes, Delete takes one away, and one key copies it out to the clipboard.

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT};

const PREFIX: &[u8] = b"\x1b[109;5u";
const DELETE: &[u8] = b"\x1b[3~";
const CTRL_Y: &[u8] = b"\x1b[121;5u";

fn set(daemon: &TestDaemon, name: &str, text: &str) {
    let (ok, why) = daemon
        .command(
            "script.set-buffer",
            &[&format!("buffer={name}"), "--", text],
        )
        .unwrap();
    assert!(ok, "{why}");
}

fn client_with_shell(daemon: &TestDaemon) -> TestClient {
    let mut client = daemon
        .attach(AttachOptions::new().size(101, 31))
        .expect("attach");
    client.wait_for_prompt().unwrap();
    client
}

fn open_list(client: &mut TestClient) {
    client.send(PREFIX);
    client.send(b"b");
    client.wait_for_text("Buffers").unwrap_or_else(|e| {
        panic!("{e:?}\n{}", client.screen_text());
    });
}

#[test]
fn prefix_then_b_lists_the_buffers_newest_first_with_the_start_of_each() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    set(&daemon, "older", "echo old-text");
    set(&daemon, "newer", "echo new-text");
    open_list(&mut client);
    let text = client.screen_text();
    let new_at = text.find("newer").expect("the newer buffer");
    let old_at = text.find("older").expect("the older buffer");
    assert!(new_at < old_at, "{text}");
    assert!(text.contains("13 bytes  echo new-text"), "{text}");
    client.send(b"\x1b");
}

#[test]
fn enter_pastes_the_chosen_buffer_into_the_pane_and_closes_the_list() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    set(&daemon, "a", "echo chosen-one");
    set(&daemon, "b", "echo not-this");
    open_list(&mut client);
    // The newest is chosen first; one down is the older.
    client.send(b"\x1b[B");
    client.send(b"\r");
    // The list goes and the text is typed after the prompt.
    assert!(
        client.wait_until(WAIT, |c| {
            let t = c.screen_text();
            !t.contains("Buffers") && t.contains("echo chosen-one")
        }),
        "{}",
        client.screen_text()
    );
    assert!(!client.screen_text().contains("not-this"));
}

#[test]
fn delete_takes_the_chosen_buffer_away_and_the_list_goes_when_none_is_left() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    set(&daemon, "a", "first-text");
    set(&daemon, "b", "second-text");
    open_list(&mut client);
    client.send(DELETE);
    assert!(
        client.wait_until(WAIT, |c| {
            let t = c.screen_text();
            t.contains("Buffers") && t.contains("first-text") && !t.contains("second-text")
        }),
        "{}",
        client.screen_text()
    );
    client.send(DELETE);
    assert!(
        client.wait_until(WAIT, |c| !c.screen_text().contains("Buffers")),
        "{}",
        client.screen_text()
    );
    let (_, list) = daemon.command("script.list-buffers", &[]).unwrap();
    assert_eq!(list, "");
}

#[test]
fn ctrl_y_copies_the_chosen_buffer_out_without_making_another_buffer() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    set(&daemon, "a", "out-to-clipboard");
    open_list(&mut client);
    client.send(CTRL_Y);
    assert!(client.wait_until(WAIT, |c| !c.clipboard_writes.is_empty()));
    assert_eq!(client.clipboard_writes, vec![b"out-to-clipboard".to_vec()]);
    assert!(client.wait_until(WAIT, |c| !c.screen_text().contains("Buffers")));
    let (_, list) = daemon.command("script.list-buffers", &[]).unwrap();
    assert_eq!(list.lines().count(), 1, "{list}");
}

#[test]
fn with_no_buffer_the_key_says_so_and_opens_nothing() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.send(PREFIX);
    client.send(b"b");
    client.wait_for_text("no buffer").unwrap();
    assert!(!client.screen_text().contains("Buffers"));
}

#[test]
fn a_copy_from_copy_mode_is_a_buffer_the_list_shows_and_pastes() {
    let daemon = TestDaemon::start();
    let mut client = client_with_shell(&daemon);
    client.type_line("echo copy-me-please");
    client.wait_for_row("copy-me-please").unwrap();
    client.send(PREFIX);
    client.send(b"[");
    client.send(b"V");
    client.send(b"y");
    assert!(client.wait_until(WAIT, |c| !c.clipboard_writes.is_empty()));
    let (_, list) = daemon.command("script.list-buffers", &[]).unwrap();
    assert_eq!(list.lines().count(), 1, "{list}");
    assert!(list.starts_with("buffer0000\t"), "{list}");
    open_list(&mut client);
    assert!(client.screen_text().contains("buffer0000"));
}
