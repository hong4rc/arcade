//! Images a pane's program draws with the kitty graphics protocol (`[terminal] allow-images`):
//! the commands that name a virtual image reach the host terminal, the placeholder cells that
//! show it stay inside the pane, and both go away with the window, the pane and the program.

use std::time::Duration;

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT};

const PREFIX: &[u8] = b"\x1b[109;5u";
const PLACEHOLDER: char = '\u{10EEEE}';

/// One placeholder cell as a `printf` format: U+10EEEE and two combining marks, in octal bytes.
const CELL: &str = r"\364\216\273\256\314\205\314\205";

fn daemon(allow: bool) -> TestDaemon {
    TestDaemon::start_with(move |c| c.config.allow_images = allow)
}

fn start(daemon: &TestDaemon) -> TestClient {
    let mut client = daemon
        .attach(AttachOptions::new().size(100, 30).named("img"))
        .unwrap();
    client.wait_for_prompt().unwrap();
    client
}

fn split(client: &mut TestClient) {
    client.send(PREFIX);
    client.send(b"|");
    assert!(client.wait_until(WAIT, |c| c.screen_text().contains('│')));
    client.wait_for_prompt().ok();
}

/// Where the pane on the left ends: the column of the divider.
fn divider_column(client: &TestClient) -> usize {
    client
        .screen_rows()
        .iter()
        .find_map(|r| r.chars().position(|c| c == '│'))
        .expect("a divider")
}

/// A line of the shell that sends image `id` (a virtual placement) and draws `cells` placeholder
/// cells coloured with the number.
fn draw(id: u8, cells: usize) -> String {
    format!(
        "printf '\\033_Gi={id},a=T,U=1,f=24,s=1,v=1,q=2;AAAA\\033\\\\\\033[38;2;0;0;{id}m{}\\033[0m\\n'",
        CELL.repeat(cells)
    )
}

fn command(id: u8) -> Vec<u8> {
    format!("Gi={id},a=T,U=1,f=24,s=1,v=1,q=2;AAAA").into_bytes()
}

fn delete(id: u8) -> Vec<u8> {
    format!("Ga=d,d=I,i={id},q=2").into_bytes()
}

/// The columns, per row, of the placeholder cells the host terminal shows.
fn placeholders(client: &mut TestClient) -> Vec<(usize, usize)> {
    let screen = client.screen.screen().unwrap();
    let mut found = Vec::new();
    for (y, row) in screen.iter().enumerate() {
        for (x, cell) in row.iter().enumerate() {
            if cell.text.starts_with(PLACEHOLDER) {
                found.push((y, x));
            }
        }
    }
    found
}

fn settle(client: &mut TestClient) {
    client.wait_until(Duration::from_millis(400), |_| false);
}

#[test]
fn nothing_is_passed_to_the_host_unless_the_setting_is_on() {
    let daemon = daemon(false);
    let mut client = start(&daemon);
    client.type_line(&draw(7, 3));
    client.type_line("echo done-$((20+22))");
    client.wait_for_text("done-42").unwrap();
    settle(&mut client);
    assert!(client.host_images.is_empty());
    assert!(!client.raw_output.windows(3).any(|w| w == b"\x1b_G"));
}

#[test]
fn a_virtual_image_reaches_the_host_with_the_host_told_not_to_answer() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(&draw(7, 3));
    assert!(client.wait_until(WAIT, |c| !c.host_images.is_empty()));
    assert_eq!(client.host_images, vec![command(7)]);
    assert!(client.wait_until(WAIT, |c| placeholders(c).len() == 3));
    // The colour that names the image came through with the cells.
    let (y, x) = placeholders(&mut client)[0];
    assert_eq!(
        client.style_at(y as u16, x as u16).fg,
        arcade_term::Color::Rgb(0, 0, 7)
    );
}

#[test]
fn a_display_at_the_cursor_and_a_query_are_not_passed() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(
        "printf '\\033_Gi=3,a=T,f=24,s=1,v=1;AAAA\\033\\\\\\033_Gi=4,a=q,s=1,v=1,t=d,f=24;AAAA\\033\\\\\\033_Ga=d,d=c\\033\\\\'; echo done-$((20+22))",
    );
    client.wait_for_text("done-42").unwrap();
    settle(&mut client);
    assert!(client.host_images.is_empty(), "{:?}", client.host_images);
    assert!(!client.raw_output.windows(3).any(|w| w == b"\x1b_G"));
}

#[test]
fn placeholders_stay_inside_their_pane_however_much_the_program_draws() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    split(&mut client);
    let divider = divider_column(&client);
    // More cells than the pane is wide: the terminal of the pane wraps them.
    client.type_line(&draw(9, 80));
    assert!(client.wait_until(WAIT, |c| placeholders(c).len() == 80));
    let cells = placeholders(&mut client);
    assert!(
        cells.iter().all(|(_, x)| *x > divider),
        "a placeholder left the right pane (divider at column {divider}): {cells:?}"
    );
    let rows = client.screen_rows();
    for (y, _) in &cells {
        // The row of the divider still has its divider.
        assert_eq!(rows[*y].chars().nth(divider), Some('│'), "row {y}");
    }
}

#[test]
fn a_program_takes_back_only_its_own_images() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(&draw(5, 2));
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 1));
    split(&mut client);
    client.type_line(&draw(6, 2));
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 2));
    // The right pane says "delete everything" (which, to the host, is every image of every pane).
    client.type_line("printf '\\033_Ga=d,d=A,q=2\\033\\\\'");
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 3));
    settle(&mut client);
    assert_eq!(
        client.host_images,
        vec![command(5), command(6), delete(6)],
        "the left pane's image must stay"
    );
}

#[test]
fn a_delete_by_position_does_not_reach_the_host() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(&draw(5, 1));
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 1));
    client.type_line(
        "printf '\\033_Ga=d,d=c\\033\\\\\\033_Ga=d,d=z,z=0\\033\\\\\\033_Ga=d,d=I,i=99\\033\\\\'; echo done-$((20+22))",
    );
    client.wait_for_text("done-42").unwrap();
    settle(&mut client);
    assert_eq!(client.host_images, vec![command(5)]);
}

#[test]
fn the_placeholders_leave_with_the_window_and_come_back_with_it() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(&draw(8, 4));
    assert!(client.wait_until(WAIT, |c| placeholders(c).len() == 4));
    client.send(PREFIX);
    client.send(b"c");
    assert!(client.wait_until(WAIT, |c| placeholders(c).is_empty()));
    client.wait_for_prompt().unwrap();
    settle(&mut client);
    assert!(placeholders(&mut client).is_empty());
    client.send(PREFIX);
    client.send(b"1");
    assert!(client.wait_until(WAIT, |c| placeholders(c).len() == 4));
    // The image itself stayed at the host the whole time: nothing was sent or taken back.
    assert_eq!(client.host_images, vec![command(8)]);
}

#[test]
fn closing_the_pane_takes_its_images_back_from_the_host() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    split(&mut client);
    client.type_line(&draw(5, 1));
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 1));
    client.type_line("exit");
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 2));
    assert_eq!(client.host_images, vec![command(5), delete(5)]);
    assert!(client.wait_until(WAIT, |c| placeholders(c).is_empty()));
}

#[test]
fn an_image_sent_in_pieces_reaches_the_host_in_pieces_in_order() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(
        "printf '\\033_Gi=2,a=T,U=1,f=24,s=1,v=1,m=1,q=2;AAAA\\033\\\\\\033_Gm=1;BBBB\\033\\\\\\033_Gm=0;CCCC\\033\\\\'",
    );
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 3));
    assert_eq!(
        client.host_images,
        vec![
            b"Gi=2,a=T,U=1,f=24,s=1,v=1,m=1,q=2;AAAA".to_vec(),
            b"Gm=1,q=2;BBBB".to_vec(),
            b"Gm=0,q=2;CCCC".to_vec(),
        ]
    );
}

#[test]
fn the_files_a_program_names_are_never_named_to_the_host() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    client.type_line(
        "printf '\\033_Gi=2,a=T,U=1,f=100,t=f;L2V0Yy9wYXNzd2Q=\\033\\\\'; echo done-$((20+22))",
    );
    client.wait_for_text("done-42").unwrap();
    settle(&mut client);
    assert!(client.host_images.is_empty());
}

#[test]
fn a_client_that_does_not_read_is_not_sent_images_without_end() {
    let daemon = daemon(true);
    let mut client = start(&daemon);
    let dir = daemon.dir().to_path_buf();
    let one = dir.join("one-image");
    let mut line = b"\x1b_Gi=1,a=t,f=24,s=1,v=1,q=2;".to_vec();
    line.extend(std::iter::repeat_n(b'A', 60 * 1024));
    line.extend_from_slice(b"\x1b\\");
    std::fs::write(&one, &line).unwrap();
    // About 18 MiB of images, written while the client reads nothing. The shell makes a file once
    // the last one is written, which the test waits for without reading the client: a busy
    // machine can take longer than any fixed sleep, and a client that reads may be sent images.
    let written = dir.join("written");
    client.type_line(&format!(
        "i=0; while [ $i -lt 300 ]; do cat {}; i=$((i+1)); done; touch {}; echo done-$((20+22))",
        one.display(),
        written.display()
    ));
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while !written.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the images were never all written"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    client.wait_for_text("done-42").unwrap();
    settle(&mut client);
    let received: usize = client.host_images.iter().map(Vec::len).sum();
    assert!(
        received < 8 * 1024 * 1024,
        "the daemon queued {received} bytes of images for a client that was not reading"
    );
    assert!(received > 0);
}

#[test]
fn a_client_that_moves_to_another_session_has_its_images_taken_back() {
    let daemon = daemon(true);
    let mut beta = daemon
        .attach(AttachOptions::new().size(100, 30).named("beta"))
        .unwrap();
    beta.wait_for_prompt().unwrap();
    beta.detach();
    assert!(beta.wait_closed(WAIT));
    let mut client = start(&daemon);
    client.type_line(&draw(5, 2));
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 1));
    assert!(daemon.command("session.switch", &["beta"]).unwrap().0);
    assert!(client.wait_until(WAIT, |c| c.host_images.len() == 2));
    assert_eq!(client.host_images, vec![command(5), delete(5)]);
    settle(&mut client);
    assert_eq!(client.host_images.len(), 2, "taken back once");
}

#[test]
fn a_client_that_is_replaced_has_its_images_taken_back_and_the_new_one_gets_no_delete() {
    let daemon = daemon(true);
    let mut first = start(&daemon);
    first.type_line(&draw(5, 2));
    assert!(first.wait_until(WAIT, |c| c.host_images.len() == 1));
    let mut second = daemon
        .attach(AttachOptions::new().size(100, 30).existing(Some("img")))
        .unwrap();
    second.wait_for_prompt().unwrap();
    assert!(first.wait_until(WAIT, |c| c.host_images.len() == 2));
    assert_eq!(first.host_images, vec![command(5), delete(5)]);
    // Closing the pane now writes nothing to the client that never had the image.
    second.type_line("exit");
    settle(&mut second);
    assert!(second.host_images.is_empty(), "{:?}", second.host_images);
}
