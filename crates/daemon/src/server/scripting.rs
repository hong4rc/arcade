//! The commands that make, choose, rename, close and resize things from outside (`arcade
//! new-window`, `split-window`, `select-pane`, `select-window`, `rename-window`,
//! `rename-session`, `kill-pane`, `kill-window`, `resize-pane`), and the ones that ask
//! (`list-windows`, `display-message`). Each one does what the key of the same name does, through
//! the same functions (`actions.rs`); what is added here is the naming of the target and the
//! options a key has no room for. A request is `script.<verb>` with `key=value` words, then `--`
//! and the words of a program or a name.

use super::actions::{Ctx, Size, Spawn};
use super::notices::fields;
use super::*;
use crate::commands::Command;
use crate::format::{Field, Template};
use crate::layout::{Axis, Direction, LayoutError};

/// The fields a format given to a script may use.
const FIELDS: &[Field] = &[
    Field::Name,
    Field::Title,
    Field::Program,
    Field::Directory,
    Field::Session,
    Field::Number,
    Field::Pane,
    Field::Size,
];

/// The longest a size, a name or a format may be.
const MAX_WORD: usize = 4096;

pub(super) fn parse_size(text: &str) -> Result<Size, String> {
    let bad = || format!("not a size: {text:?} (cells, or a percentage such as 30%)");
    match text.strip_suffix('%') {
        Some(p) => match p.parse::<u16>() {
            Ok(p) if (1..=99).contains(&p) => Ok(Size::Percent(p)),
            _ => Err(bad()),
        },
        None => match text.parse::<u16>() {
            Ok(n) if n >= 1 => Ok(Size::Cells(n)),
            _ => Err(bad()),
        },
    }
}

impl Server {
    pub(super) fn script_command(&mut self, name: &str, args: &[String]) -> (bool, String) {
        self.script_run(name, args)
            .map_or_else(|e| (false, e), |t| (true, t))
    }

    fn ctx_of_pane(&self, pane: u64) -> Result<Ctx, String> {
        self.locate_pane(pane)
            .map(|(session, window)| Ctx {
                session,
                window,
                pane,
            })
            .ok_or_else(|| format!("no such pane: {pane}"))
    }

    fn ctx_of_window(&self, session: u64, window: u64) -> Result<Ctx, String> {
        let pane = self
            .sessions
            .get(&session)
            .and_then(|s| s.window(window))
            .map(|w| w.focus)
            .ok_or_else(|| "no such window".to_string())?;
        Ok(Ctx {
            session,
            window,
            pane,
        })
    }

    /// The pane the command runs in, when the request says so (`own=`).
    fn own_pane(&self, f: &std::collections::HashMap<&str, &str>) -> Result<Option<u64>, String> {
        match f.get("own") {
            None => Ok(None),
            Some(text) => {
                let id = text
                    .parse::<u64>()
                    .ok()
                    .filter(|id| self.locate_pane(*id).is_some())
                    .ok_or_else(|| format!("the pane this command runs in is gone: {text}"))?;
                Ok(Some(id))
            }
        }
    }

    /// The session a `-t` names, as tmux reads it: `%<pane>` (the session that holds the pane), a
    /// session's name, or `<session>:<window>` (the part before the first colon; nothing before
    /// it is the session of the pane the command runs in). With no `-t`, the session of the pane
    /// the command runs in. Not a guess: neither is an error.
    fn session_target(&self, f: &std::collections::HashMap<&str, &str>) -> Result<u64, String> {
        let own = |this: &Self| match this.own_pane(f)? {
            Some(pane) => Ok(this.ctx_of_pane(pane)?.session),
            None => Err(
                "no session to act on: give -t <session>, or run this inside an Arcade pane"
                    .to_string(),
            ),
        };
        let Some(text) = f.get("target") else {
            return own(self);
        };
        let text = text.trim();
        if text.len() > 1 && text.starts_with('%') && text[1..].bytes().all(|b| b.is_ascii_digit())
        {
            return Ok(self.ctx_of_pane(self.resolve_target(text)?)?.session);
        }
        let name = text.split(':').next().unwrap_or(text);
        if name.is_empty() && text.contains(':') {
            return own(self);
        }
        let found: Vec<u64> = self
            .sessions
            .values()
            .filter(|s| s.name == name)
            .map(|s| s.id)
            .collect();
        match found[..] {
            [one] => Ok(one),
            [] => Err(format!("no such session: {name}")),
            _ => Err(format!("several sessions are called {name:?}")),
        }
    }

    /// The window a `-t` names: `<session>:<window>` (a number or a name; nothing after the colon
    /// is the one shown), `%<pane>` (the window that holds the pane), a bare number or name in the
    /// session of the pane the command runs in,
    /// else the window of that pane.
    fn window_target(
        &self,
        f: &std::collections::HashMap<&str, &str>,
    ) -> Result<(u64, u64), String> {
        let own = self.own_pane(f)?;
        let Some(text) = f.get("target") else {
            let pane = own.ok_or_else(|| {
                "no window to act on: give -t <session>:<window>, or run this inside an Arcade pane"
                    .to_string()
            })?;
            let ctx = self.ctx_of_pane(pane)?;
            return Ok((ctx.session, ctx.window));
        };
        let text = text.trim();
        // `%<pane>` names the window that holds that pane, as in tmux.
        if text.len() > 1 && text.starts_with('%') && text[1..].bytes().all(|b| b.is_ascii_digit())
        {
            let ctx = self.ctx_of_pane(self.resolve_target(text)?)?;
            return Ok((ctx.session, ctx.window));
        }
        let windows = if text.contains(':') {
            self.find_windows(text)?
        } else {
            let pane = own.ok_or_else(|| {
                format!("window {text:?} needs its session: write <session>:{text}")
            })?;
            let session = self.ctx_of_pane(pane)?.session;
            let name = &self
                .sessions
                .get(&session)
                .ok_or_else(|| "no such session".to_string())?
                .name;
            self.find_windows(&format!("{name}:{text}"))?
        };
        match windows[..] {
            [one] => Ok(one),
            _ => Err(format!(
                "{text:?} names {} windows: give the session, and a number or a name that is only one",
                windows.len()
            )),
        }
    }

    fn pane_target(&self, f: &std::collections::HashMap<&str, &str>) -> Result<Ctx, String> {
        let target = f.get("target").ok_or("no target pane given")?;
        self.ctx_of_pane(self.resolve_target(target)?)
    }

    /// As `pane_target`, for a command that works on the layout of the window: the pane of a
    /// popup is not in it, so a focus or a size given to it would leave the window with a pane
    /// that is gone when the popup closes.
    fn layout_target(&self, f: &std::collections::HashMap<&str, &str>) -> Result<Ctx, String> {
        let ctx = self.pane_target(f)?;
        let in_layout = self
            .sessions
            .get(&ctx.session)
            .and_then(|s| s.window(ctx.window))
            .is_some_and(|w| w.layout.contains(ctx.pane));
        if in_layout {
            Ok(ctx)
        } else {
            Err(format!(
                "pane {} is a popup: it is not in the layout of the window",
                ctx.pane
            ))
        }
    }

    /// What a format says about a pane: the session and window it is in, its title, the program
    /// in the foreground, its directory (the whole path), its number and its size. A field with
    /// nothing to say is empty, and the text around it stays.
    pub(super) fn expand_format(&self, pane_id: u64, format: &str) -> Result<String, String> {
        if format.len() > MAX_WORD {
            return Err("the format is too long".to_string());
        }
        let template = Template::parse(format, FIELDS)?;
        let ctx = self.ctx_of_pane(pane_id)?;
        let session = self.sessions.get(&ctx.session).ok_or("no such session")?;
        let window = session.window(ctx.window).ok_or("no such window")?;
        let pane = self.panes.get(&pane_id).ok_or("no such pane")?;
        Ok(template.render_literal(|field| match field {
            Field::Session => session.name.clone(),
            Field::Number => window.number.to_string(),
            Field::Name => window.name.clone(),
            Field::Title => pane.title.clone().unwrap_or_default(),
            Field::Program => {
                pty::foreground_program(pane.master.as_raw_fd(), pane.pid).unwrap_or_default()
            }
            Field::Directory => pty::read_cwd(pane.pid).unwrap_or_default(),
            Field::Pane => pane_id.to_string(),
            Field::Size => format!("{}x{}", pane.term.cols(), pane.term.rows()),
        }))
    }

    /// The directory a `-c` gave, which must be there.
    fn directory_of(f: &std::collections::HashMap<&str, &str>) -> Result<Option<String>, String> {
        match f.get("dir") {
            Some(d) if !std::path::Path::new(d).is_dir() => Err(format!("no such directory: {d}")),
            Some(d) => Ok(Some((*d).to_string())),
            None => Ok(None),
        }
    }

    fn spawn_from(
        f: &std::collections::HashMap<&str, &str>,
        words: &[String],
    ) -> Result<Spawn, String> {
        let directory = match f.get("dir") {
            Some(d) if !std::path::Path::new(d).is_dir() => {
                return Err(format!("no such directory: {d}"));
            }
            Some(d) => Some((*d).to_string()),
            None => None,
        };
        if f.get("name").is_some_and(|n| n.len() > MAX_WORD) {
            return Err("the name is too long".to_string());
        }
        Ok(Spawn {
            directory,
            name: f.get("name").map(|n| (*n).to_string()),
            command: words.to_vec(),
            detached: f.contains_key("detach"),
            remain: f.contains_key("remain"),
            size: match f.get("size") {
                Some(size) => Some(parse_size(size)?),
                None => None,
            },
        })
    }

    /// `arcade pipe-pane`: a copy of everything the pane prints goes to a command; no command
    /// stops it. A command given while one runs replaces it, and with `only` it closes it instead
    /// (so one key can turn it on and off), as in tmux.
    fn pipe_pane(&mut self, pane_id: u64, command: &str, only: bool) -> Result<String, String> {
        let was = self
            .panes
            .get_mut(&pane_id)
            .ok_or("no such pane")?
            .pipe
            .take()
            .is_some();
        if self.panes.get(&pane_id).is_some_and(|p| p.dead) {
            return Err("the pane is dead: its program ended".to_string());
        }
        if was {
            self.pipe_changed(pane_id, "stopped");
        }
        if command.trim().is_empty() || (only && was) {
            return Ok(String::new());
        }
        let pane = self.panes.get(&pane_id).ok_or("no such pane")?;
        let cwd = pty::read_cwd(pane.pid).unwrap_or_default();
        let env = vec![
            ("ARCADE".to_string(), self.socket_path.display().to_string()),
            ("ARCADE_PANE".to_string(), pane_id.to_string()),
        ];
        let handle = crate::pipeout::PipeHandle::spawn(
            command,
            std::path::Path::new(&cwd),
            &env,
            self.waker.clone(),
            &self.helper_commands,
        )
        .map_err(|e| format!("the command did not start: {e}"))?;
        if let Some(pane) = self.panes.get_mut(&pane_id) {
            pane.pipe = Some(handle);
        }
        self.pipe_changed(pane_id, "started");
        Ok(String::new())
    }

    fn script_run(&mut self, name: &str, args: &[String]) -> Result<String, String> {
        let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
        let f = fields(&args[..split]);
        let words = args.get(split + 1..).unwrap_or(&[]);
        let format = f.get("format").copied().unwrap_or("{pane}");
        match name {
            "script.new-window" => {
                let session = self.session_target(&f)?;
                let spawn = Self::spawn_from(&f, words)?;
                let current = self
                    .sessions
                    .get(&session)
                    .ok_or("no such session")?
                    .current_window()
                    .id;
                let ctx = self.ctx_of_window(session, current)?;
                let pane = self.new_window_with(ctx, spawn)?;
                self.expand_format(pane, format)
            }
            "script.split-window" => {
                let ctx = self.layout_target(&f)?;
                let axis = match f.get("axis").copied() {
                    Some("h") => Axis::LeftRight,
                    _ => Axis::TopBottom,
                };
                let spawn = Self::spawn_from(&f, words)?;
                let pane = self.split_pane_with(ctx, axis, spawn)?;
                self.expand_format(pane, format)
            }
            "script.select-pane" => {
                let ctx = self.layout_target(&f)?;
                self.unzoom(ctx);
                self.set_focus(ctx, ctx.pane);
                Ok(String::new())
            }
            "script.select-window" => {
                let (session, window) = self.window_target(&f)?;
                self.select_window(session, window);
                Ok(String::new())
            }
            "script.rename-window" => {
                let (session, window) = self.window_target(&f)?;
                let new = f.get("name").ok_or("no name given")?;
                if new.len() > MAX_WORD {
                    return Err("the name is too long".to_string());
                }
                let ctx = self.ctx_of_window(session, window)?;
                self.execute_in(ctx, Command::WindowRename(Some((*new).to_string())))
            }
            "script.rename-session" => {
                let session = self.session_target(&f)?;
                let new = f
                    .get("name")
                    .filter(|n| !n.is_empty())
                    .ok_or("no name given")?;
                if new.len() > MAX_WORD {
                    return Err("the name is too long".to_string());
                }
                let current = self
                    .sessions
                    .get(&session)
                    .ok_or("no such session")?
                    .current_window()
                    .id;
                let ctx = self.ctx_of_window(session, current)?;
                self.execute_in(ctx, Command::SessionRename(Some((*new).to_string())))
            }
            "script.kill-pane" => {
                let ctx = self.pane_target(&f)?;
                self.execute_in(ctx, Command::PaneClose)
            }
            "script.kill-window" => {
                let (session, window) = self.window_target(&f)?;
                let panes: Vec<u64> = self
                    .sessions
                    .get(&session)
                    .and_then(|s| s.window(window))
                    .ok_or("no such window")?
                    .layout
                    .rects()
                    .into_iter()
                    .map(|(p, _)| p)
                    .collect();
                for pane in panes {
                    if let Some(p) = self.panes.get_mut(&pane) {
                        p.exit_note = Some("closed".to_string());
                    }
                    self.close_pane(pane);
                }
                Ok(String::new())
            }
            "script.resize-pane" => {
                let ctx = self.layout_target(&f)?;
                if f.contains_key("zoom") {
                    return self.execute_in(ctx, Command::PaneZoom);
                }
                let number = |key: &str| -> Result<Option<u16>, String> {
                    match f.get(key) {
                        None => Ok(None),
                        Some(t) => match t.parse::<u16>() {
                            Ok(n) if n >= 1 => Ok(Some(n)),
                            _ => Err(format!("-{key} needs a size of 1 or more")),
                        },
                    }
                };
                let (x, y) = (number("x")?, number("y")?);
                let step = match f.get("direction").copied() {
                    Some(d) => {
                        let direction = match d {
                            "L" => Direction::Left,
                            "R" => Direction::Right,
                            "U" => Direction::Up,
                            "D" => Direction::Down,
                            _ => return Err(format!("not a direction: {d}")),
                        };
                        Some((direction, number("amount")?.unwrap_or(1)))
                    }
                    None => None,
                };
                if x.is_none() && y.is_none() && step.is_none() {
                    return Err("resize-pane needs -x, -y, -L, -R, -U, -D or -Z".to_string());
                }
                if let Some((direction, amount)) = step {
                    self.resize_pane_by(ctx, direction, amount)?;
                }
                for (want, axis) in [(x, Axis::LeftRight), (y, Axis::TopBottom)] {
                    let Some(want) = want else { continue };
                    self.unzoom(ctx);
                    let window = self
                        .sessions
                        .get_mut(&ctx.session)
                        .and_then(|s| s.window_mut(ctx.window))
                        .ok_or("no such window")?;
                    window
                        .layout
                        .set_extent(ctx.pane, axis, want)
                        .map_err(|e| match e {
                            LayoutError::TooSmall => {
                                "cannot resize: a pane would be too small".to_string()
                            }
                            LayoutError::NothingThere => {
                                "no divider to move for that size".to_string()
                            }
                            LayoutError::NoSuchPane => "no such pane".to_string(),
                        })?;
                    self.window_changed(ctx);
                }
                Ok(String::new())
            }
            "script.respawn-pane" => {
                let ctx = self.pane_target(&f)?;
                let dir = Self::directory_of(&f)?;
                self.respawn_pane(ctx.pane, f.contains_key("kill"), dir, words)?;
                Ok(String::new())
            }
            "script.respawn-window" => {
                let (session, window) = self.window_target(&f)?;
                let panes: Vec<u64> = self
                    .sessions
                    .get(&session)
                    .and_then(|s| s.window(window))
                    .ok_or("no such window")?
                    .layout
                    .rects()
                    .into_iter()
                    .map(|(p, _)| p)
                    .collect();
                if !words.is_empty() && panes.len() > 1 {
                    return Err(
                        "a command cannot be given for a window of several panes: use respawn-pane"
                            .to_string(),
                    );
                }
                let kill = f.contains_key("kill");
                if !kill
                    && panes
                        .iter()
                        .any(|p| self.panes.get(p).is_some_and(|p| !p.dead))
                {
                    return Err(
                        "the window still has a pane that runs a program: use -k to end it first"
                            .to_string(),
                    );
                }
                let dir = Self::directory_of(&f)?;
                for pane in panes {
                    self.respawn_pane(pane, kill, dir.clone(), words)?;
                }
                Ok(String::new())
            }
            "script.list-windows" => {
                let mut sessions: Vec<&Session> = self.sessions.values().collect();
                sessions.sort_by_key(|s| s.id);
                let only = if f.contains_key("target") {
                    Some(self.session_target(&f)?)
                } else {
                    None
                };
                let mut out = String::new();
                for s in sessions {
                    if only.is_some_and(|id| id != s.id) {
                        continue;
                    }
                    for w in &s.windows {
                        out.push_str(&format!(
                            "{}\t{}\t{}\t{}\t{}\n",
                            plain_field(&s.name),
                            w.number,
                            plain_field(&w.name),
                            w.layout.len(),
                            u8::from(s.current == w.id),
                        ));
                    }
                }
                Ok(out)
            }
            "script.environment" => {
                let session = self.session_target(&f)?;
                let env = &self.sessions.get(&session).ok_or("no such session")?.env;
                let shell = f.contains_key("shell");
                let mut out = String::new();
                for name in &self.config.environment_update {
                    let prefix = format!("{name}=");
                    let value = env.iter().find_map(|e| e.strip_prefix(&prefix));
                    match (value, shell) {
                        (Some(v), false) => out.push_str(&format!("{name}={v}\n")),
                        (None, false) => out.push_str(&format!("-{name}\n")),
                        (Some(v), true) => {
                            out.push_str(&format!("{name}={}; export {name};\n", shell_quote(v)));
                        }
                        (None, true) => out.push_str(&format!("unset {name};\n")),
                    }
                }
                Ok(out)
            }
            "script.pipe-pane" => {
                let ctx = self.pane_target(&f)?;
                let command = words.join(" ");
                if command.len() > MAX_WORD {
                    return Err("the command is too long".to_string());
                }
                self.pipe_pane(ctx.pane, &command, f.contains_key("only"))
            }
            "script.list-buffers"
            | "script.show-buffer"
            | "script.set-buffer"
            | "script.delete-buffer"
            | "script.paste-buffer" => self.buffer_script(name, &f, words, |s| {
                let target = f.get("target").ok_or("no target pane given")?;
                s.resolve_target(target)
            }),
            "script.popup" => {
                let ctx = self.pane_target(&f)?;
                self.script_popup(ctx, &f, words)
            }
            "script.display" => {
                let ctx = self.pane_target(&f)?;
                let text = f.get("format").ok_or("no format given")?;
                self.expand_format(ctx.pane, text)
            }
            other => Err(format!("unknown command: {other}")),
        }
    }
}

/// A text for one field of a tab separated line: no control character that would break the line.
fn plain_field(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// A word for a shell, in single quotes.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_quoted_for_a_shell() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn sizes_are_cells_or_percentages() {
        assert_eq!(parse_size("5"), Ok(Size::Cells(5)));
        assert_eq!(parse_size("30%"), Ok(Size::Percent(30)));
        for bad in ["", "0", "0%", "100%", "-1", "5x", "%"] {
            assert!(parse_size(bad).is_err(), "{bad}");
        }
    }
}
