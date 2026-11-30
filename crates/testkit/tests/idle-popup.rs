//! A popup that stands, fifty buffers and numbers that came and went cost nothing while nothing
//! happens: no wake-up is left for any of them. Its processor time is the processor time of this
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

#[test]
fn a_popup_buffers_and_finished_numbers_cost_no_processor_time_at_rest() {
    let daemon = TestDaemon::start_with(|c| c.config.display_time = Duration::from_secs(1));
    let mut client = daemon
        .attach(AttachOptions::new().size(100, 30).named("work"))
        .unwrap();
    client.wait_for_prompt().unwrap();
    let _ = idle_for(&mut client, Duration::from_secs(1));
    let without = idle_for(&mut client, Duration::from_secs(5));

    for n in 0..60 {
        let (ok, why) = daemon
            .command("script.set-buffer", &["--", &format!("buffer text {n}")])
            .unwrap();
        assert!(ok, "{why}");
    }
    // Numbers come and go on their own.
    client.send(b"\x1b[109;5u");
    client.send(b"Q");
    let (_, listing) = daemon.command("pane.list", &[]).unwrap();
    let pane = listing.split('\t').next().unwrap().to_string();
    let (ok, why) = daemon
        .command("script.popup", &[&format!("target={pane}"), "--", "cat"])
        .unwrap();
    assert!(ok, "{why}");
    assert!(client.wait_until(WAIT, |c| c.region(25, 7, 1, 1)[0] == "┌"));
    let _ = idle_for(&mut client, Duration::from_secs(2));
    let with = idle_for(&mut client, Duration::from_secs(5));
    eprintln!(
        "idle processor time over 5 s: {without:?} without, {with:?} with a popup and fifty buffers"
    );
    assert!(with < Duration::from_millis(100), "{with:?}");
    assert!(
        with <= without + Duration::from_millis(50),
        "{with:?} against {without:?}"
    );
}
