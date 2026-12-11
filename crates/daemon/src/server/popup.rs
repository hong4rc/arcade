//! `arcade popup`: a floating pane over the window shown, with a frame and a title, that takes
//! the keys and the mouse until its program ends or it is closed.
//!
//! A popup can also be hidden (`popup.toggle`): it is not drawn and takes no keys, but its program
//! goes on, and the same key shows it again as it was. The tab of its window says it is there.
//!
//! The popup's pane lives in `Server::panes` like any other, so `list-panes`, `capture-pane`,
//! `send-keys` and `wait` reach it by its number; it is not in the window's layout, so no
//! command that splits, swaps or sizes panes meets it. It is drawn over the panes on every
//! update while it stands (`frame.rs`), by the same path as a pane: the snapshot of its terminal
//! is blitted into the screen, with a frame around it.

use super::actions::{Ctx, Size, Spawn};
use super::*;
use crate::compose::text_cells;
use crate::theme::{self, Role, Symbol};

/// The size a popup has when nothing says otherwise, as in tmux: half of the window.
pub(super) const DEFAULT_SIZE: Size = Size::Percent(50);

/// The least a popup measures across, in cells: its frame and one cell of its pane.
const LEAST: u16 = 3;

/// What stands over a window.
pub(super) struct Popup {
    pub pane: PaneId,
    pub width: Size,
    pub height: Size,
    /// The column and row of its top left corner within the window; centred when none.
    pub x: Option<u16>,
    pub y: Option<u16>,
    pub title: String,
    /// Not drawn and taking no keys, while its program goes on (`popup.toggle`).
    pub hidden: bool,
}

impl Window {
    /// The popup that stands over the window, drawn and taking the keys: not a hidden one.
    pub(super) fn shown_popup(&self) -> Option<&Popup> {
        self.popup.as_ref().filter(|p| !p.hidden)
    }
}

/// What a request for a popup says.
pub(super) struct PopupSpec {
    pub command: Vec<String>,
    pub directory: Option<String>,
    pub width: Size,
    pub height: Size,
    pub x: Option<u16>,
    pub y: Option<u16>,
    pub title: String,
    /// `-E`: the popup closes when the command ends, whatever its status. Without it a command
    /// that ended well closes it and one that failed leaves it, with what it printed.
    pub close_always: bool,
}

fn extent(size: Size, whole: u16) -> u16 {
    let wanted = match size {
        Size::Cells(n) => n,
        Size::Percent(p) => (u32::from(whole) * u32::from(p) / 100) as u16,
    };
    wanted.clamp(LEAST.min(whole), whole)
}

impl Popup {
    /// The frame's place within a window of `area`.
    pub fn outer(&self, area: Rect) -> Rect {
        let w = extent(self.width, area.w);
        let h = extent(self.height, area.h);
        let x = self
            .x
            .unwrap_or((area.w - w) / 2)
            .min(area.w.saturating_sub(w));
        let y = self
            .y
            .unwrap_or((area.h - h) / 2)
            .min(area.h.saturating_sub(h));
        Rect::new(area.x + x, area.y + y, w, h)
    }

    /// The pane's place within a window of `area`: inside the frame.
    pub fn inner(&self, area: Rect) -> Rect {
        let o = self.outer(area);
        Rect::new(
            o.x + 1,
            o.y + 1,
            o.w.saturating_sub(2).max(1),
            o.h.saturating_sub(2).max(1),
        )
    }

    /// What to lay over the screen for the frame, with the window's top at row `origin`: the
    /// strips of the top and bottom edges and of the two sides, as `(x, y, rows)`.
    pub fn frame(&self, area: Rect, origin: u16) -> Vec<(u16, u16, Vec<Vec<arcade_term::Cell>>)> {
        box_strips(
            self.outer(area),
            origin,
            &self.title,
            theme::style(Role::PickerFrame),
            theme::style(Role::PickerTitle),
        )
    }
}

/// What to lay over the screen for a frame on the edge of `o`, with the window's top at row
/// `origin` and `title` on the top edge: the strips of the top and bottom edges and of the two
/// sides, as `(x, y, rows)`. Nothing when `o` has no room for a frame.
pub(super) fn box_strips(
    o: Rect,
    origin: u16,
    title: &str,
    line: arcade_term::Style,
    title_style: arcade_term::Style,
) -> Vec<(u16, u16, Vec<Vec<arcade_term::Cell>>)> {
    if o.w < LEAST || o.h < LEAST {
        return Vec::new();
    }
    let side = |symbol: Symbol| text_cells(theme::symbol(symbol), line);
    let across = usize::from(o.w) - 2;
    let mut top = side(Symbol::PickerTopLeft);
    let title: String = title.chars().take(across.saturating_sub(2)).collect();
    let mut used = 0;
    if !title.is_empty() {
        let cells = text_cells(&format!(" {title} "), title_style);
        used = cells.len().min(across);
        top.extend(cells.into_iter().take(across));
    }
    for _ in used..across {
        top.extend(side(Symbol::PickerHorizontal));
    }
    top.extend(side(Symbol::PickerTopRight));
    let mut bottom = side(Symbol::PickerBottomLeft);
    for _ in 0..across {
        bottom.extend(side(Symbol::PickerHorizontal));
    }
    bottom.extend(side(Symbol::PickerBottomRight));
    let middle = usize::from(o.h) - 2;
    let bar = side(Symbol::PickerVertical);
    vec![
        (o.x, o.y + origin, vec![top]),
        (o.x, o.y + origin + o.h - 1, vec![bottom]),
        (o.x, o.y + origin + 1, vec![bar.clone(); middle]),
        (o.x + o.w - 1, o.y + origin + 1, vec![bar; middle]),
    ]
}

impl Server {
    /// Open a popup over a window, which has none. The number of its pane comes back.
    pub(super) fn open_popup(&mut self, ctx: Ctx, spec: PopupSpec) -> Result<u64, String> {
        let session = self
            .sessions
            .get(&ctx.session)
            .ok_or_else(|| "no such session".to_string())?;
        let window = session
            .window(ctx.window)
            .ok_or_else(|| "no such window".to_string())?;
        match &window.popup {
            Some(p) if p.hidden => {
                return Err(
                    "this window has a hidden popup: show it (popup.toggle) or close it (popup.close)"
                        .to_string(),
                );
            }
            Some(_) => return Err("this window has a popup: close it first".to_string()),
            None => {}
        }
        let title: String = if spec.title.is_empty() {
            spec.command.join(" ")
        } else {
            spec.title.clone()
        }
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
        let popup = Popup {
            pane: 0,
            width: spec.width,
            height: spec.height,
            x: spec.x,
            y: spec.y,
            title,
            hidden: false,
        };
        let inner = popup.inner(window.layout.area());
        let cwd = match spec.directory {
            Some(d) => d,
            None => self
                .pane_directory(window.focus)
                .unwrap_or_else(|_| session.cwd.clone()),
        };
        let env = session.env.clone();
        let argv = Spawn {
            command: spec.command,
            ..Default::default()
        }
        .argv();
        let mut pane = self.spawn_pane(
            PaneSpec {
                argv,
                cwd,
                cols: inner.w,
                rows: inner.h,
                remain: Remain::Never,
                reuse: None,
            },
            &env,
        )?;
        // The setting that keeps panes does not keep a popup: its own rule is the one below.
        pane.remain = if spec.close_always {
            Remain::Never
        } else {
            Remain::Failed
        };
        let pane_id = pane.id;
        self.panes.insert(pane_id, pane);
        if let Some(session) = self.sessions.get_mut(&ctx.session)
            && let Some(window) = session.window_mut(ctx.window)
        {
            window.popup = Some(Popup {
                pane: pane_id,
                ..popup
            });
            session.relayout = true;
            session.chrome_dirty = true;
        }
        self.log.line(&format!(
            "popup {pane_id} opened over window {} of session {}",
            ctx.window, ctx.session
        ));
        Ok(pane_id)
    }

    /// Take the popup of a window away and end what runs in it. False when there was none.
    pub(super) fn close_popup(&mut self, session_id: u64, window_id: u64) -> bool {
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return false;
        };
        let Some(pane) = session
            .window_mut(window_id)
            .and_then(|w| w.popup.take())
            .map(|p| p.pane)
        else {
            return false;
        };
        session.relayout = true;
        session.chrome_dirty = true;
        // A key or a drag that began over the popup is no longer anyone's.
        session.drag = None;
        self.drop_pane(pane);
        self.log
            .line(&format!("popup {pane} closed in session {session_id}"));
        true
    }

    /// Close every popup of a session: the client that looked at them has gone.
    pub(super) fn close_session_popups(&mut self, session_id: u64) {
        let windows: Vec<u64> = self
            .sessions
            .get(&session_id)
            .map(|s| {
                s.windows
                    .iter()
                    .filter(|w| w.popup.is_some())
                    .map(|w| w.id)
                    .collect()
            })
            .unwrap_or_default();
        for window in windows {
            self.close_popup(session_id, window);
        }
    }

    /// Hide every popup of a session, whose programs go on: the client that looked at them has
    /// gone, and the popups are there, hidden, when one comes back.
    pub(super) fn hide_session_popups(&mut self, session_id: u64) {
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return;
        };
        for window in &mut session.windows {
            if let Some(popup) = window.popup.as_mut() {
                popup.hidden = true;
            }
        }
        session.drag = None;
        session.chrome_dirty = true;
    }

    /// `popup.toggle`: over the window the session shows, open a popup when there is none (with
    /// `words` as its command, or the shell), hide it when it is shown, and show it when it is
    /// hidden. What runs in a hidden popup goes on.
    pub(super) fn toggle_popup(&mut self, ctx: Ctx, words: Vec<String>) -> Result<String, String> {
        let session = self
            .sessions
            .get_mut(&ctx.session)
            .ok_or_else(|| "no such session".to_string())?;
        let Some(popup) = session
            .window_mut(ctx.window)
            .ok_or_else(|| "no such window".to_string())?
            .popup
            .as_mut()
        else {
            let spec = PopupSpec {
                command: words,
                directory: None,
                width: DEFAULT_SIZE,
                height: DEFAULT_SIZE,
                x: None,
                y: None,
                title: String::new(),
                close_always: false,
            };
            return self.open_popup(ctx, spec).map(|_| String::new());
        };
        popup.hidden = !popup.hidden;
        let hidden = popup.hidden;
        let pane = popup.pane;
        session.relayout = true;
        session.chrome_dirty = true;
        // A key or a drag that began over the popup, or under it, is no longer anyone's.
        session.drag = None;
        if hidden {
            self.log
                .line(&format!("popup {pane} hidden in session {}", ctx.session));
            Ok("popup hidden: what runs in it goes on".to_string())
        } else {
            self.sync_popup_size(ctx.session);
            self.log
                .line(&format!("popup {pane} shown in session {}", ctx.session));
            Ok(String::new())
        }
    }

    /// Close every popup there is.
    pub(super) fn close_all_popups(&mut self) {
        let sessions: Vec<u64> = self.sessions.keys().copied().collect();
        for id in sessions {
            self.close_session_popups(id);
        }
    }

    /// `popup.close`: close the popup over the window the session shows.
    pub(super) fn popup_close_command(&mut self, session_id: u64) -> Result<String, String> {
        let window = self
            .sessions
            .get(&session_id)
            .ok_or_else(|| "no such session".to_string())?
            .current;
        if self.close_popup(session_id, window) {
            Ok(String::new())
        } else {
            Err("no popup is open".to_string())
        }
    }

    /// Give the pane of the popup the size its room has now: the window may have changed size.
    pub(super) fn sync_popup_size(&mut self, session_id: u64) {
        let Some((pane, inner)) = self
            .sessions
            .get(&session_id)
            .map(|s| s.current_window())
            .and_then(|w| w.popup.as_ref().map(|p| (p.pane, p.inner(w.layout.area()))))
        else {
            return;
        };
        self.set_pane_size(pane, inner.w, inner.h);
    }

    /// The popup shown over the window a session shows, as the room its pane takes on the
    /// client's screen. None when the popup is hidden.
    pub(super) fn popup_rooms(&self, session: &Session) -> Option<(PaneId, Rect)> {
        let window = session.current_window();
        let popup = window.shown_popup()?;
        let origin = window_origin(session.rows, session.bar(self.config.status_position));
        let inner = popup.inner(window.layout.area());
        Some((
            popup.pane,
            Rect::new(inner.x, inner.y + origin, inner.w, inner.h),
        ))
    }

    /// `script.popup`: the fields are `target` (a pane of the window to open it over), `width`,
    /// `height`, `x`, `y`, `dir`, `title`, `close` (the `-E`), then `--` and the command.
    pub(super) fn script_popup(
        &mut self,
        ctx: Ctx,
        f: &std::collections::HashMap<&str, &str>,
        words: &[String],
    ) -> Result<String, String> {
        let size = |key: &str| match f.get(key) {
            Some(text) => super::scripting::parse_size(text),
            None => Ok(DEFAULT_SIZE),
        };
        let place = |key: &str| match f.get(key) {
            Some(text) => text
                .parse::<u16>()
                .map(Some)
                .map_err(|_| format!("not a position: {text:?} (a number of cells)")),
            None => Ok(None),
        };
        let directory = match f.get("dir") {
            Some(d) if !std::path::Path::new(d).is_dir() => {
                return Err(format!("no such directory: {d}"));
            }
            Some(d) => Some((*d).to_string()),
            None => None,
        };
        let spec = PopupSpec {
            command: words.to_vec(),
            directory,
            width: size("width")?,
            height: size("height")?,
            x: place("x")?,
            y: place("y")?,
            title: f.get("title").copied().unwrap_or("").to_string(),
            close_always: f.contains_key("close"),
        };
        Ok(self.open_popup(ctx, spec)?.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn popup(width: Size, height: Size, x: Option<u16>, y: Option<u16>) -> Popup {
        Popup {
            pane: 1,
            width,
            height,
            x,
            y,
            title: String::new(),
            hidden: false,
        }
    }

    #[test]
    fn a_popup_is_half_the_window_and_centred_unless_it_is_told_otherwise() {
        let area = Rect::new(0, 0, 100, 40);
        let p = popup(DEFAULT_SIZE, DEFAULT_SIZE, None, None);
        assert_eq!(p.outer(area), Rect::new(25, 10, 50, 20));
        assert_eq!(p.inner(area), Rect::new(26, 11, 48, 18));
        let p = popup(Size::Cells(30), Size::Percent(25), Some(2), Some(3));
        assert_eq!(p.outer(area), Rect::new(2, 3, 30, 10));
    }

    #[test]
    fn a_popup_never_sticks_out_of_the_window_nor_gets_smaller_than_its_frame() {
        let area = Rect::new(0, 0, 40, 10);
        let p = popup(Size::Cells(500), Size::Cells(500), Some(30), Some(30));
        assert_eq!(p.outer(area), Rect::new(0, 0, 40, 10));
        let p = popup(Size::Cells(20), Size::Cells(4), Some(35), Some(9));
        assert_eq!(p.outer(area), Rect::new(20, 6, 20, 4));
        let p = popup(Size::Cells(1), Size::Cells(1), None, None);
        let outer = p.outer(area);
        assert_eq!((outer.w, outer.h), (3, 3));
        assert_eq!((p.inner(area).w, p.inner(area).h), (1, 1));
        // A window smaller than the frame: the popup is the window, and draws no frame.
        let tiny = Rect::new(0, 0, 2, 2);
        assert_eq!(p.outer(tiny), Rect::new(0, 0, 2, 2));
        assert!(p.frame(tiny, 0).is_empty());
    }

    #[test]
    fn the_frame_has_a_title_cut_to_fit_and_four_edges() {
        let area = Rect::new(0, 0, 40, 10);
        let mut p = popup(Size::Cells(12), Size::Cells(5), Some(1), Some(1));
        p.title = "a long title that does not fit".to_string();
        let edges = p.frame(area, 1);
        assert_eq!(edges.len(), 4);
        let (x, y, rows) = &edges[0];
        assert_eq!((*x, *y, rows.len(), rows[0].len()), (1, 2, 1, 12));
        let top: String = rows[0].iter().map(|c| c.text.as_str()).collect();
        let (left, right) = (
            theme::symbol(Symbol::PickerTopLeft),
            theme::symbol(Symbol::PickerTopRight),
        );
        assert!(top.starts_with(&format!("{left} a long")), "{top}");
        assert!(top.ends_with(right), "{top}");
        assert_eq!(edges[1].1, 2 + 4);
        assert_eq!(edges[2].2.len(), 3);
        assert_eq!(edges[3].0, 1 + 11);
    }
}
