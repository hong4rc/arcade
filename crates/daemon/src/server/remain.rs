//! A pane that stays after its program ended (`remain-on-exit`, `new-window -R`), and the
//! commands that start a program in it again (`respawn-pane`, `respawn-window`).
//!
//! A pane that stays is not closed: it keeps its screen and its number, reads nothing and takes no
//! input, and says on its last line how the program ended. Nothing in the loop looks at it any
//! more (its terminal is let go of by the poller), so it costs nothing while it waits.

use super::actions::Ctx;
use super::*;

/// What the last line of a pane that stayed says about how its program ended, from the note the
/// exit left (`describe_exit`).
fn ending(note: Option<&str>) -> String {
    match note {
        Some("exited") => "status 0".to_string(),
        Some(n) if n.starts_with("exited with status ") => {
            format!("status {}", &n["exited with status ".len()..])
        }
        Some(n) if n.starts_with("killed by signal ") => {
            format!("signal {}", &n["killed by signal ".len()..])
        }
        _ => "status unknown".to_string(),
    }
}

impl Server {
    /// Whether a pane whose program ended stays, from how it was made and how the program ended.
    pub(super) fn stays_after_exit(&self, pane_id: u64) -> bool {
        // A server that is stopping closes what ends.
        self.stopping.is_none()
            && self.panes.get(&pane_id).is_some_and(|p| match p.remain {
                Remain::Never => false,
                Remain::Always => true,
                Remain::Failed => p.exit_code != Some(0),
            })
    }

    /// Keep a pane whose program ended (and whose last output was read): it shows how the program
    /// ended, the commands that wait on it are told, and it is no longer read from or written to.
    pub(super) fn hold_dead_pane(&mut self, pane_id: u64) {
        let Some(pane) = self.panes.get_mut(&pane_id) else {
            return;
        };
        pane.dead = true;
        pane.read_pending = false;
        pane.input.clear();
        pane.slave = None;
        pane.copy = None;
        // What the program left running in its group is hung up now, as when a pane closes; the
        // process number is not kept for later, when the system may have given it to another.
        pty::signal_group(pane.pid, libc::SIGHUP);
        let fd = pane.master.as_raw_fd();
        let _ = self.poll.registry().deregister(&mut SourceFd(&fd));
        let line = format!(
            "Pane is dead ({}, {})",
            ending(pane.exit_note.as_deref()),
            crate::sysstat::format_time("%a %b %e %H:%M:%S %Y")
        );
        // The line goes under what the program printed (on the cursor's row when that is empty).
        let (x, _) = pane.term.cursor_position();
        let lead = if x > 0 { "\r\n" } else { "\r" };
        pane.term.feed(format!("{lead}{line}").as_bytes());
        pane.dirty = true;
        let had_pipe = pane.pipe.take().is_some();
        let sends: Vec<_> = pane.sends.drain(..).collect();
        let exit_code = pane.exit_code;
        pane.output_seq += 1;
        self.end_pane_waits(pane_id, exit_code);
        if let Some(pane) = self.panes.get_mut(&pane_id) {
            pane.tap = None;
        }
        if had_pipe {
            self.pipe_changed(pane_id, "stopped");
        }
        for client in sends.into_iter().filter_map(|send| send.client) {
            self.finish_command(
                client,
                false,
                "the program of the pane ended before everything was sent".to_string(),
            );
        }
        if let Some((session, window)) = self.locate_pane(pane_id) {
            if let Some(s) = self.sessions.get_mut(&session) {
                s.chrome_dirty = true;
            }
            self.log.line(&format!(
                "pane {pane_id} stays: its program ended ({}) in window {window}",
                ending(
                    self.panes
                        .get(&pane_id)
                        .and_then(|p| p.exit_note.as_deref())
                )
            ));
        }
    }

    /// Start a program in a pane again, with the same number and place. `command` empty starts
    /// what the pane started before. A pane whose program still runs is only started again when
    /// `kill` says so. The screen and the history start over.
    pub(super) fn respawn_pane(
        &mut self,
        pane_id: u64,
        kill: bool,
        directory: Option<String>,
        command: &[String],
    ) -> Result<(), String> {
        let old = self.panes.get(&pane_id).ok_or("no such pane")?;
        if !old.dead && !kill {
            return Err(format!(
                "pane {pane_id} still runs a program: use -k to end it first"
            ));
        }
        let argv = if command.is_empty() {
            old.argv.clone()
        } else {
            super::actions::Spawn {
                command: command.to_vec(),
                ..Default::default()
            }
            .argv()
        };
        let cwd = match directory {
            Some(d) => d,
            None if std::path::Path::new(&old.start_dir).is_dir() => old.start_dir.clone(),
            None => self
                .locate_pane(pane_id)
                .and_then(|(s, _)| self.sessions.get(&s))
                .map(|s| s.cwd.clone())
                .unwrap_or_default(),
        };
        let env = self
            .locate_pane(pane_id)
            .and_then(|(s, _)| self.sessions.get(&s))
            .map(|s| s.env.clone())
            .unwrap_or_default();
        let spec = PaneSpec {
            argv,
            cwd,
            cols: old.term.cols(),
            rows: old.term.rows(),
            remain: old.remain,
            reuse: Some(pane_id),
        };
        let was_alive = !old.dead;
        let mut new = self.spawn_pane(spec, &env)?;
        if was_alive {
            // The waits on the old program end with the way it was ended.
            self.end_pane_waits(pane_id, Some(128 + libc::SIGKILL));
        }
        self.take_back_images(pane_id);
        let Some(mut old) = self.panes.remove(&pane_id) else {
            return Err("no such pane".to_string());
        };
        if was_alive {
            pty::signal_group(old.pid, libc::SIGKILL);
        }
        let fd = old.master.as_raw_fd();
        let _ = self.poll.registry().deregister(&mut SourceFd(&fd));
        self.targets.remove(&old.token.0);
        // What watches the pane, and what was sent to it, goes on with the new program.
        new.capture = old.capture.take();
        new.pipe = old.pipe.take();
        new.tap = old.tap.take();
        new.sends = std::mem::take(&mut old.sends);
        self.panes.insert(pane_id, new);
        if let Some((session, window)) = self.locate_pane(pane_id) {
            self.window_changed(Ctx {
                session,
                window,
                pane: pane_id,
            });
        }
        Ok(())
    }
}
