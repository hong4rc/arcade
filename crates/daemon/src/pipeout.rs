//! Copying what a pane prints into a command (`arcade pipe-pane`).
//!
//! The loop that serves the panes only hands the bytes of each read to a queue; a thread of its
//! own writes them to the command's standard input, so a command that reads slowly never slows a
//! pane down. The queue is bounded: bytes that do not fit are dropped, counted, and said in the
//! stream itself (one line, before the next bytes that fit) and in `arcade window log`; nothing
//! is dropped without a word. The thread ends when the command ends or the handle is dropped,
//! and then waits for the command (a short while) so that no process is left behind.

use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use std::time::Instant;

/// The most bytes that wait for the command, for one pane.
pub const QUEUE_LIMIT: usize = 4 * 1024 * 1024;

/// How long the command gets, after the pane is done, to read what is left and end by itself.
const END_GRACE: Duration = Duration::from_secs(5);

#[derive(Default)]
struct State {
    queue: VecDeque<Vec<u8>>,
    queued: usize,
    /// The handle is gone: write what is left, then end.
    closed: bool,
    /// The thread has ended (the command ended, or it could not be written to).
    finished: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

/// The numbers of the commands that run now for one daemon (each is its own process group), until
/// each has been waited for.
pub type Running = Arc<Mutex<Vec<u32>>>;

/// End every command in `running` and leave no process behind: the ones whose input was closed
/// get until `until` to end by themselves; what is left is killed, with everything it started,
/// and waited for. For a daemon that is about to stop or to replace its program, where nothing
/// would wait for them afterwards.
pub fn end_all(running: &Running, until: Instant) {
    let wait_empty = |limit: Instant| {
        while running.lock().is_ok_and(|r| !r.is_empty()) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_empty(until);
    if let Ok(left) = running.lock() {
        for pid in left.iter() {
            // SAFETY: signalling the command's own process group; the number stays in the list
            // until the command has been waited for.
            unsafe {
                libc::kill(-(*pid as i32), libc::SIGKILL);
            }
        }
    }
    wait_empty(Instant::now() + Duration::from_secs(2));
}

/// The pane's side of a pipe to a command.
pub struct PipeHandle {
    shared: Arc<Shared>,
    /// What the loop has read since the last [`PipeHandle::push`].
    staged: Vec<u8>,
    /// Bytes dropped since the queue last had room for a line that says so.
    dropped: u64,
    /// The first drop of this run of losses has been reported.
    began_said: bool,
    pid: u32,
}

/// What a push has to say about the bytes the queue could not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    /// Bytes began to be dropped just now (said once until the loss is written into the stream).
    Began,
    /// The loss of this many bytes has just been written into the stream.
    Told(u64),
}

/// The line that stands in the stream for bytes that were dropped.
pub fn dropped_line(bytes: u64) -> String {
    format!(
        "\n[arcade: {bytes} bytes of the pane were dropped: the command did not read fast enough]\n"
    )
}

impl PipeHandle {
    /// Start `command` under `/bin/sh -c`, in `cwd`, with its output and errors thrown away. The
    /// daemon's loop is woken (`waker`) when the command ends, so that the pane can say so.
    pub fn spawn(
        command: &str,
        cwd: &Path,
        env: &[(String, String)],
        waker: Arc<mio::Waker>,
        running: &Running,
    ) -> std::io::Result<PipeHandle> {
        use std::os::unix::process::CommandExt;
        let mut child = Command::new("/bin/sh");
        child
            .arg("-c")
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        if cwd.is_dir() {
            child.current_dir(cwd);
        }
        for (k, v) in env {
            child.env(k, v);
        }
        let mut child = child.spawn()?;
        let pid = child.id();
        if let Ok(mut r) = running.lock() {
            r.push(pid);
        }
        let stdin = child.stdin.take();
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
        });
        // One thread waits for the command to end (it uses no processor while it waits), another
        // writes to it. Either can see the end first; both leave the other free to stop.
        let waiter = shared.clone();
        let running = running.clone();
        std::thread::Builder::new()
            .name("arcade-pipe-wait".to_string())
            .spawn(move || {
                let _ = child.wait();
                if let Ok(mut r) = running.lock() {
                    r.retain(|p| *p != pid);
                }
                if let Ok(mut s) = waiter.state.lock() {
                    s.finished = true;
                }
                waiter.wake.notify_all();
                let _ = waker.wake();
            })?;
        let writer = shared.clone();
        std::thread::Builder::new()
            .name("arcade-pipe-pane".to_string())
            .spawn(move || run(&writer, stdin))?;
        Ok(PipeHandle {
            shared,
            staged: Vec::new(),
            dropped: 0,
            began_said: false,
            pid,
        })
    }

    /// What a pane printed: kept until [`PipeHandle::push`].
    pub fn feed(&mut self, bytes: &[u8]) {
        self.staged.extend_from_slice(bytes);
    }

    /// Give the thread what was fed (one copy; nothing waits for the thread). Says so when bytes
    /// began to be dropped (once), and when the loss has just been written into the stream.
    pub fn push(&mut self) -> Option<Loss> {
        if self.staged.is_empty() {
            return None;
        }
        let chunk = std::mem::take(&mut self.staged);
        let Ok(mut s) = self.shared.state.lock() else {
            return None;
        };
        if s.finished || s.queued + chunk.len() > QUEUE_LIMIT {
            if s.finished {
                return None;
            }
            self.dropped += chunk.len() as u64;
            return (!std::mem::replace(&mut self.began_said, true)).then_some(Loss::Began);
        }
        let mut told = None;
        if self.dropped > 0 {
            let line = dropped_line(self.dropped).into_bytes();
            s.queued += line.len();
            s.queue.push_back(line);
            told = Some(Loss::Told(self.dropped));
            self.dropped = 0;
            self.began_said = false;
        }
        s.queued += chunk.len();
        s.queue.push_back(chunk);
        self.shared.wake.notify_one();
        told
    }

    /// Whether the command has ended (or cannot be written to any more).
    pub fn finished(&self) -> bool {
        self.shared.state.lock().is_ok_and(|s| s.finished)
    }
}

impl Drop for PipeHandle {
    fn drop(&mut self) {
        if let Ok(mut s) = self.shared.state.lock() {
            if !self.staged.is_empty() && s.queued + self.staged.len() <= QUEUE_LIMIT {
                let chunk = std::mem::take(&mut self.staged);
                s.queued += chunk.len();
                s.queue.push_back(chunk);
            }
            s.closed = true;
            if s.finished {
                return;
            }
        }
        self.shared.wake.notify_one();
        // A command that does not read is stuck in the thread's write: after the grace time it
        // is killed, which ends the write.
        let (shared, pid) = (self.shared.clone(), self.pid);
        let _ = std::thread::Builder::new()
            .name("arcade-pipe-reap".to_string())
            .spawn(move || {
                std::thread::sleep(END_GRACE + Duration::from_secs(1));
                if shared.state.lock().is_ok_and(|s| !s.finished) {
                    // SAFETY: signalling the command's own process group, which is not ended.
                    unsafe {
                        libc::kill(-(pid as i32), libc::SIGKILL);
                    }
                }
            });
    }
}

/// Write the queue to the command until the handle is dropped (and the queue is empty), the
/// command ends, or it stops reading; then close its input, so that it sees the end.
fn run(shared: &Shared, stdin: Option<std::process::ChildStdin>) {
    let Some(mut stdin) = stdin else {
        return;
    };
    loop {
        let chunk = {
            let Ok(mut s) = shared.state.lock() else {
                return;
            };
            loop {
                if s.finished {
                    break None;
                }
                if let Some(chunk) = s.queue.pop_front() {
                    s.queued -= chunk.len();
                    break Some(chunk);
                }
                if s.closed {
                    break None;
                }
                s = match shared.wake.wait(s) {
                    Ok(s) => s,
                    Err(_) => return,
                };
            }
        };
        let Some(chunk) = chunk else { break };
        if stdin.write_all(&chunk).is_err() {
            break;
        }
    }
    drop(stdin);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waker() -> Arc<mio::Waker> {
        let poll = mio::Poll::new().unwrap();
        Arc::new(mio::Waker::new(poll.registry(), mio::Token(1)).unwrap())
    }

    fn wait_finished(handle: &PipeHandle) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !handle.finished() {
            assert!(Instant::now() < deadline, "the command did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn what_is_fed_reaches_the_command_in_order_and_the_command_can_end_first() {
        let dir = std::env::temp_dir().join(format!("arcade-pipeout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        let mut handle = PipeHandle::spawn(
            &format!("cat > {}", out.display()),
            &dir,
            &[],
            waker(),
            &Running::default(),
        )
        .unwrap();
        for part in ["one\n", "two\n", "three\n"] {
            handle.feed(part.as_bytes());
            assert_eq!(handle.push(), None);
        }
        drop(handle);
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::fs::read_to_string(&out).unwrap_or_default() != "one\ntwo\nthree\n" {
            assert!(
                Instant::now() < deadline,
                "{:?}",
                std::fs::read_to_string(&out)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_command_that_ends_is_seen_to_have_finished() {
        let mut handle =
            PipeHandle::spawn("true", Path::new("/"), &[], waker(), &Running::default()).unwrap();
        wait_finished(&handle);
        handle.feed(b"late");
        assert_eq!(
            handle.push(),
            None,
            "nothing is queued for a finished command"
        );
    }

    #[test]
    fn a_command_that_does_not_read_makes_bytes_drop_and_the_loss_is_told_once_there_is_room() {
        let mut handle = PipeHandle::spawn(
            "sleep 30",
            Path::new("/"),
            &[],
            waker(),
            &Running::default(),
        )
        .unwrap();
        let block = vec![b'x'; 1024 * 1024];
        // The thread takes the first block and stays in its write, since the command never reads
        // and a block is larger than the pipe's own buffer. Wait for that first, or the thread may
        // take it only once the queue has begun to drop, which makes room and a second report.
        handle.feed(&block);
        assert_eq!(handle.push(), None);
        let mut sent = block.len();
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.shared.state.lock().unwrap().queued > 0 {
            assert!(
                Instant::now() < deadline,
                "the thread never took the first block"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // The rest queues, then drops.
        let mut said = Vec::new();
        for _ in 0..40 {
            handle.feed(&block);
            sent += block.len();
            if let Some(loss) = handle.push() {
                said.push(loss);
            }
        }
        assert_eq!(
            said,
            [Loss::Began],
            "said once at the first drop, and not again"
        );
        assert!(handle.dropped > 0, "{sent} bytes went in and none dropped");
        assert!(handle.dropped as usize + QUEUE_LIMIT <= sent + 70 * 1024);
        let line = dropped_line(7);
        assert!(line.starts_with('\n') && line.ends_with('\n'));
        assert!(line.contains("7 bytes"));
        drop(handle);
    }
}
