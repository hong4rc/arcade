//! `pane.display-numbers`: a number over each pane of the window shown, for a moment. The key of a
//! number goes to that pane; any other key ends it and is not given to the pane. The numbers are
//! drawn with every update while they stand (`frame.rs`), and cost nothing once they are gone.

use super::actions::Ctx;
use super::*;
use crate::panenumbers;

/// The numbers standing over a window.
pub(super) struct PaneNumbers {
    pub window: u64,
    pub until: Instant,
}

impl Server {
    /// Show the numbers over the panes of the window the session shows.
    pub(super) fn display_pane_numbers(&mut self, session_id: u64) -> Result<String, String> {
        let until = Instant::now() + self.config.display_time;
        let session = self
            .sessions
            .get_mut(&session_id)
            .ok_or_else(|| "no such session".to_string())?;
        if session.client.is_none() {
            return Err("no one looks at this session, so there is nothing to show".to_string());
        }
        session.pane_numbers = Some(PaneNumbers {
            window: session.current,
            until,
        });
        session.relayout = true;
        session.chrome_dirty = true;
        Ok(String::new())
    }

    fn end_pane_numbers(&mut self, session_id: u64) -> Option<PaneNumbers> {
        let session = self.sessions.get_mut(&session_id)?;
        let numbers = session.pane_numbers.take()?;
        // What the numbers covered is drawn again.
        session.relayout = true;
        session.chrome_dirty = true;
        Some(numbers)
    }

    /// A key while the numbers stand: the key of a pane's number goes to that pane, and any key
    /// ends them. True when the numbers were there, which is when the key is theirs.
    pub(super) fn pane_numbers_key(&mut self, session_id: u64, key: arcade_term::Key) -> bool {
        let Some(numbers) = self.end_pane_numbers(session_id) else {
            return false;
        };
        let typed = match key.code {
            arcade_term::Code::Char(c) if !key.mods.ctrl && !key.mods.alt => {
                panenumbers::position_of(c)
            }
            _ => None,
        };
        let Some(position) = typed else {
            return true;
        };
        let pane = self
            .sessions
            .get(&session_id)
            .and_then(|s| s.window(numbers.window))
            .and_then(|w| w.layout.rects().get(position).map(|(pane, _)| *pane));
        if let Some(pane) = pane {
            let ctx = Ctx {
                session: session_id,
                window: numbers.window,
                pane,
            };
            self.unzoom(ctx);
            self.set_focus(ctx, pane);
        }
        true
    }

    /// Whether numbers stand over the window of the session, which ends them (for a mouse press
    /// or a paste, which belong to nothing under them).
    pub(super) fn dismiss_pane_numbers(&mut self, session_id: u64) -> bool {
        self.end_pane_numbers(session_id).is_some()
    }

    /// End the numbers whose time is up, or whose window is no longer the one shown.
    pub(super) fn expire_pane_numbers(&mut self, now: Instant) {
        let over: Vec<u64> = self
            .sessions
            .values()
            .filter(|s| {
                s.pane_numbers
                    .as_ref()
                    .is_some_and(|n| now >= n.until || n.window != s.current)
            })
            .map(|s| s.id)
            .collect();
        for id in over {
            self.end_pane_numbers(id);
        }
    }

    /// When the numbers that stand are to go.
    pub(super) fn pane_numbers_due(&self) -> Option<Instant> {
        self.sessions
            .values()
            .filter_map(|s| s.pane_numbers.as_ref().map(|n| n.until))
            .min()
    }
}
