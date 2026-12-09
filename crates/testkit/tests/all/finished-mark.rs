//! The mark of a command that ended after a long run (the shell's prompt marks) is left on the
//! tab only for a pane that nobody looks at: it goes the moment its pane is looked at, and it is
//! not raised for a command that ends in the pane that is looked at.

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon};
use std::time::Duration;

const MARK: &str = "\u{25cf}";

fn config() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("arc-finished-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.toml");
    // Some of these read the mark on the tab of the window in view: it shows there only with the
    // quiet current tab off.
    std::fs::write(
        &file,
        "[status]\nfinished-after = 1\nquiet-current-tab = false\n",
    )
    .unwrap();
    file
}

/// A command that runs for `seconds` as far as the shell's marks tell.
fn long_command(client: &mut TestClient, seconds: u32, code: u32) {
    client.type_line(&format!(
        "printf '\\033]133;C\\007'; sleep {seconds}; printf '\\033]133;D;{code}\\007'"
    ));
}

fn bar_has_mark(client: &mut TestClient) -> bool {
    client.status_row().contains(MARK)
}

#[test]
fn a_command_that_ends_out_of_sight_leaves_a_mark_that_goes_when_its_pane_is_looked_at() {
    let path = config();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    long_command(&mut client, 2, 0);
    let (ok, why) = daemon.command("window.new", &[]).unwrap();
    assert!(ok, "{why}");
    // It ends while the first window is hidden: its tab shows the mark.
    assert!(
        client.wait_until(Duration::from_secs(6), bar_has_mark),
        "no mark: {}",
        client.status_row()
    );
    // Selecting that window takes it away at once, with nothing else changing on the bar.
    let (ok, why) = daemon.command("window.select", &["1"]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(2), |c| !bar_has_mark(c)),
        "the mark stayed: {}",
        client.status_row()
    );
}

#[test]
fn a_command_that_ends_in_the_pane_that_is_looked_at_leaves_no_mark() {
    let path = config();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    long_command(&mut client, 2, 0);
    client.wait_until(Duration::from_secs(5), |_| false);
    assert!(!bar_has_mark(&mut client), "{}", client.status_row());
}

#[test]
fn a_failed_command_is_taken_away_the_same_way() {
    let path = config();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    long_command(&mut client, 2, 1);
    let (ok, why) = daemon.command("window.new", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(6), |c| c
            .status_row()
            .contains('\u{2717}')),
        "no mark: {}",
        client.status_row()
    );
    let (ok, why) = daemon.command("window.select", &["1"]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(2), |c| !c
            .status_row()
            .contains('\u{2717}')),
        "the mark stayed: {}",
        client.status_row()
    );
}

#[test]
fn a_command_that_ends_in_a_hidden_pane_of_the_window_leaves_a_mark_that_goes_when_it_is_drawn() {
    let path = config();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    // The left pane runs the command; the focus goes to the right pane, which is zoomed, while
    // the command runs, so the left pane is not drawn.
    long_command(&mut client, 2, 0);
    let (ok, why) = daemon.command("pane.split-right", &[]).unwrap();
    assert!(ok, "{why}");
    let (ok, why) = daemon.command("pane.zoom", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(6), bar_has_mark),
        "no mark: {}",
        client.status_row()
    );
    // Zoom off: the left pane is drawn, so it is looked at.
    let (ok, why) = daemon.command("pane.zoom", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(2), |c| !bar_has_mark(c)),
        "the mark stayed: {}",
        client.status_row()
    );
}

#[test]
fn a_command_that_ends_in_a_pane_that_is_drawn_without_the_focus_leaves_its_mark_for_a_glance() {
    let path = config();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    long_command(&mut client, 2, 0);
    let (ok, why) = daemon.command("pane.split-right", &[]).unwrap();
    assert!(ok, "{why}");
    // The pane is drawn but not in focus: the mark shows, and goes by itself after the glance.
    assert!(
        client.wait_until(Duration::from_secs(6), bar_has_mark),
        "no mark: {}",
        client.status_row()
    );
    assert!(
        client.wait_until(Duration::from_secs(6), |c| !bar_has_mark(c)),
        "the mark stayed: {}",
        client.status_row()
    );
}

#[test]
fn a_command_that_ends_while_the_terminal_is_not_looked_at_leaves_a_mark_that_goes_on_return() {
    let path = config();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    long_command(&mut client, 2, 0);
    // The host terminal loses the focus (the person looks at another program).
    client.send(b"\x1b[O");
    assert!(
        client.wait_until(Duration::from_secs(6), bar_has_mark),
        "no mark: {}",
        client.status_row()
    );
    client.send(b"\x1b[I");
    assert!(
        client.wait_until(Duration::from_secs(2), |c| !bar_has_mark(c)),
        "the mark stayed: {}",
        client.status_row()
    );
}

/// With the quiet current tab (the default) the tab of the window in view shows no end of a
/// command, except one in a pane that a zoomed pane hides: that pane cannot be seen, so the mark
/// is the only way to learn of it.
#[test]
fn the_tab_in_view_keeps_the_end_of_a_command_in_a_pane_hidden_by_a_zoom() {
    let dir = std::env::temp_dir().join(format!("arc-finished-quiet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(&path, "[status]\nfinished-after = 1\n").unwrap();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    long_command(&mut client, 2, 0);
    let (ok, why) = daemon.command("pane.split-right", &[]).unwrap();
    assert!(ok, "{why}");
    let (ok, why) = daemon.command("pane.zoom", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(6), bar_has_mark),
        "no mark: {}",
        client.status_row()
    );
    let (ok, why) = daemon.command("pane.zoom", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        client.wait_until(Duration::from_secs(2), |c| !bar_has_mark(c)),
        "the mark stayed: {}",
        client.status_row()
    );
    // The same command ending in a pane that is drawn (the right one, the focus gone to the
    // left one) leaves nothing on the tab in view.
    long_command(&mut client, 2, 0);
    let (ok, why) = daemon.command("pane.focus-left", &[]).unwrap();
    assert!(ok, "{why}");
    assert!(
        !client.wait_until(Duration::from_secs(4), bar_has_mark),
        "a mark on the tab in view: {}",
        client.status_row()
    );
}

/// A long command that ends in a hidden popup leaves the mark on the tab of the window in view,
/// with the quiet current tab on: the popup cannot be seen. Showing the popup takes it away.
#[test]
fn a_command_that_ends_in_a_hidden_popup_leaves_the_mark_on_the_tab_in_view() {
    let dir = std::env::temp_dir().join(format!("arc-finished-popup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(&path, "[status]\nfinished-after = 1\n").unwrap();
    let daemon = TestDaemon::start_with(|c| c.config_path = Some(path.clone()));
    let mut client = daemon.attach(AttachOptions::new().size(100, 30)).unwrap();
    client.wait_for_prompt().unwrap();
    let toggle = |client: &mut TestClient| {
        client.send(b"\x1b[109;5u");
        client.send(b".");
    };
    toggle(&mut client);
    assert!(
        client.wait_until(Duration::from_secs(5), |c| c.screen_text().contains('┌')),
        "{}",
        client.screen_text()
    );
    std::thread::sleep(Duration::from_millis(500));
    long_command(&mut client, 2, 0);
    std::thread::sleep(Duration::from_millis(300));
    toggle(&mut client);
    // The bar's message on hiding starts with a dot of its own: only the tabs, left of it, count.
    let tab_has_mark = |c: &mut TestClient| {
        let row = c.status_row();
        row.split(&format!("{MARK} popup hidden"))
            .next()
            .unwrap_or("")
            .contains(MARK)
    };
    assert!(!tab_has_mark(&mut client), "{}", client.status_row());
    assert!(
        client.wait_until(Duration::from_secs(6), tab_has_mark),
        "no mark: {}",
        client.status_row()
    );
    toggle(&mut client);
    assert!(
        client.wait_until(Duration::from_secs(3), |c| !tab_has_mark(c)),
        "the mark stayed: {}",
        client.status_row()
    );
}
