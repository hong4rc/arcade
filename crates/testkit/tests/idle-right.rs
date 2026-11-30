//! The right side of the status bar costs next to nothing: the figures are looked at once per
//! interval and nothing else wakes the daemon. Its processor time is the processor time of this
//! process while the test only waits (the daemon runs on a thread of it). This file holds one
//! test, so no other test shares the process.

use std::time::{Duration, Instant};

use arcade_testkit::{AttachOptions, Screened, TestClient, TestDaemon, WAIT, cpu_time};

fn idle_for(client: &mut TestClient, wait: Duration) -> Duration {
    let before = cpu_time();
    let end = Instant::now() + wait;
    while Instant::now() < end {
        client.read_more(end);
    }
    cpu_time() - before
}

fn set(daemon: &TestDaemon, file: &std::path::Path, text: &str) {
    std::fs::write(file, text).unwrap();
    let (ok, why) = daemon.command("arcade.reload-config", &[]).unwrap();
    assert!(ok, "{why}");
}

#[test]
fn the_right_side_of_the_status_bar_costs_next_to_no_processor_time() {
    let dir = std::env::temp_dir().join(format!("arc-idle-right-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.toml");
    std::fs::write(&file, "").unwrap();
    let path = file.clone();
    let daemon = TestDaemon::start_with(move |c| c.config_path = Some(path));
    let mut client = daemon
        .attach(AttachOptions::new().size(100, 30).named("work"))
        .unwrap();
    client.wait_for_prompt().unwrap();

    let _ = idle_for(&mut client, Duration::from_secs(1));
    let empty = idle_for(&mut client, Duration::from_secs(20));

    set(
        &daemon,
        &file,
        "[status]\nright = \"{cpu} {memory} {time}\"\n",
    );
    assert!(client.wait_until(WAIT, |c| c.status_row().contains('%')));
    let default = idle_for(&mut client, Duration::from_secs(20));

    set(
        &daemon,
        &file,
        "[status]\nright = \"{cpu} {memory} {time}\"\nright-interval = \"1s\"\n",
    );
    let _ = idle_for(&mut client, Duration::from_secs(2));
    let fast = idle_for(&mut client, Duration::from_secs(20));

    set(&daemon, &file, "");
    let _ = idle_for(&mut client, Duration::from_secs(2));
    let after = idle_for(&mut client, Duration::from_secs(5));
    eprintln!(
        "processor time over 20 s: right empty {empty:?}, right at 5 s {default:?}, right at 1 s {fast:?}; empty again over 5 s: {after:?}"
    );
    assert!(default < Duration::from_millis(100), "{default:?}");
    assert!(fast < Duration::from_millis(250), "{fast:?}");
    assert!(
        after < Duration::from_millis(50),
        "the timer stays after the right side is turned off: {after:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
