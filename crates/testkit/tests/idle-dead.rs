//! Panes that stayed after their program ended cost nothing while they stand: the daemon does not
//! read from them or look at them. Its processor time is the processor time of this process
//! while the test only waits (the daemon runs on a thread of it). This file holds one test, so no
//! other test shares the process.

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
fn panes_that_stayed_after_their_program_ended_cost_no_processor_time() {
    let daemon = TestDaemon::start();
    let mut client = daemon
        .attach(AttachOptions::new().size(100, 30).named("work"))
        .unwrap();
    client.wait_for_prompt().unwrap();
    let _ = idle_for(&mut client, Duration::from_secs(1));
    let without = idle_for(&mut client, Duration::from_secs(5));

    for n in 0..10 {
        let (ok, why) = daemon
            .command(
                "script.new-window",
                &[
                    "target=work",
                    "detach=1",
                    "remain=1",
                    "--",
                    "sh",
                    "-c",
                    &format!("echo finished {n}; exit {n}"),
                ],
            )
            .unwrap();
        assert!(ok, "{why}");
    }
    // The fourteenth column of the listing is empty while a program runs, else its code.
    assert!(client.wait_until(WAIT, |_| {
        let (_, listing) = daemon.command("pane.list", &[]).unwrap();
        listing
            .lines()
            .filter(|l| l.split('\t').nth(13).is_some_and(|d| !d.is_empty()))
            .count()
            == 10
    }));
    let _ = idle_for(&mut client, Duration::from_secs(1));
    let with = idle_for(&mut client, Duration::from_secs(5));
    eprintln!(
        "idle processor time over 5 s: {without:?} without, {with:?} with ten panes that stayed"
    );
    assert!(with < Duration::from_millis(100), "{with:?}");
    assert!(
        with <= without + Duration::from_millis(50),
        "{with:?} against {without:?}"
    );
}
