//! The named commands: from a name and its arguments to the operation. Keys, the `arcade run`
//! command and the configuration file all go through this one list, so that no operation can
//! be done by one of them only.

use crate::layout::{Axis, Direction};

/// The commands of copy mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyCommand {
    Left,
    Down,
    Up,
    Right,
    WordNext,
    WordBack,
    WordEnd,
    LineStart,
    LineFirstChar,
    LineEnd,
    Top,
    Bottom,
    HalfPageUp,
    HalfPageDown,
    PageUp,
    PageDown,
    SearchForward,
    SearchBackward,
    SearchNext,
    SearchPrevious,
    SelectChar,
    SelectLine,
    /// Make the selection a rectangle, or a selection by character again (tmux `rectangle-toggle`).
    RectangleToggle,
    Yank,
    YankStay,
    OpenLink,
    /// Open a jump: type what to go to, then the label of a match.
    Jump,
    /// Move the cursor to the previous / next shell prompt (OSC 133 marks).
    PromptPrevious,
    PromptNext,
    /// Select the output of the command the cursor is in; again, the one before it.
    SelectOutput,
    Cancel,
    Exit,
}

/// The commands of the floating list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListCommand {
    Up,
    Down,
    Select,
    Cancel,
    /// Take the last typed character off the filter, or all of it.
    FilterDelete,
    FilterClear,
    /// In the tree: out to the item this one is inside, into it, and lift it or put it down.
    Left,
    Right,
    Lift,
    /// In the list of notifications: clear the one on the chosen line.
    Clear,
    /// In the list of sessions: make a session, show it and ask for its name.
    New,
    /// In the list of buffers: copy the chosen buffer out to the clipboard.
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    PaneFocus(Direction),
    PaneFocusLast,
    PaneResize(Direction),
    PaneSwap(Direction),
    /// The key that starts a swap: the next movement key says with which neighbour.
    PaneSwapMode,
    PaneSplit(Axis),
    PaneZoom,
    /// Zen mode: no status bar, and the focused pane alone fills the terminal.
    PaneZen,
    PaneCopyInfo,
    /// Draw a number over each pane of the window; the key of a number goes to that pane.
    PaneDisplayNumbers,
    PaneClose,
    PanePaste,
    PaneBreak,
    /// Turn the key capture of the pane on or off (see `capture.rs`).
    PaneCaptureKeys,
    /// A new window; with a directory, its shell starts there (and the window is named after it).
    WindowNew(Option<String>),
    WindowSelect(usize),
    WindowNext,
    WindowPrevious,
    WindowLast,
    WindowRename(Option<String>),
    WindowMoveLeft,
    WindowMoveRight,
    WindowMoveToSession(Option<String>),
    WindowList,
    /// Open the tree to look and jump, with a pane lifted, or with a window lifted.
    TreeOpen,
    PaneMove,
    WindowMove,
    WindowLayoutNext,
    WindowLayoutEven,
    /// Turn on or off the sending of what is typed into the focused pane to every pane of the
    /// window.
    WindowBroadcast,
    SessionList,
    SessionSwitch(String),
    /// A new session starting in the directory of the focused pane; the name, when given, or
    /// an automatic one.
    SessionNew(Option<String>),
    SessionRename(Option<String>),
    SessionDetach,
    SessionClose(Option<String>),
    KeysList,
    Palette,
    CopyEnter,
    /// Copy the output of the last finished command of the pane, without copy mode.
    CopyLastOutput,
    Copy(CopyCommand),
    List(ListCommand),
    /// Go to the pane whose notification is the most urgent (and has waited longest), skipping
    /// the pane that is looked at.
    NotificationNext,
    NotificationList,
    BufferList,
    /// Open a popup running the words given, over the window shown, half its size and centred.
    PopupOpen(Vec<String>),
    /// Close the popup over the window shown.
    PopupClose,
    /// Over the window shown: open a popup running the words given (the shell with none) when
    /// there is none, hide it when it is shown, show it when it is hidden.
    PopupToggle(Vec<String>),
    /// Clear the notification of the pane that has the focus, or of every pane.
    NotificationClear,
    NotificationClearAll,
    ArcadeLock,
    ArcadeReloadConfig,
    ArcadeRedraw,
}

/// Every command name with the command it makes when it takes no argument (or a placeholder
/// argument). Used to check names in the configuration file.
const NAMES: &[(&str, Command)] = &[
    ("pane.focus-left", Command::PaneFocus(Direction::Left)),
    ("pane.focus-down", Command::PaneFocus(Direction::Down)),
    ("pane.focus-up", Command::PaneFocus(Direction::Up)),
    ("pane.focus-right", Command::PaneFocus(Direction::Right)),
    ("pane.focus-last", Command::PaneFocusLast),
    ("pane.resize-left", Command::PaneResize(Direction::Left)),
    ("pane.resize-down", Command::PaneResize(Direction::Down)),
    ("pane.resize-up", Command::PaneResize(Direction::Up)),
    ("pane.resize-right", Command::PaneResize(Direction::Right)),
    ("pane.swap-mode", Command::PaneSwapMode),
    ("pane.swap-left", Command::PaneSwap(Direction::Left)),
    ("pane.swap-down", Command::PaneSwap(Direction::Down)),
    ("pane.swap-up", Command::PaneSwap(Direction::Up)),
    ("pane.swap-right", Command::PaneSwap(Direction::Right)),
    ("pane.split-right", Command::PaneSplit(Axis::LeftRight)),
    ("pane.split-down", Command::PaneSplit(Axis::TopBottom)),
    ("pane.zoom", Command::PaneZoom),
    ("pane.zen", Command::PaneZen),
    ("pane.copy-info", Command::PaneCopyInfo),
    ("pane.display-numbers", Command::PaneDisplayNumbers),
    ("pane.close", Command::PaneClose),
    ("pane.paste", Command::PanePaste),
    ("pane.break", Command::PaneBreak),
    ("pane.capture-keys", Command::PaneCaptureKeys),
    ("window.new", Command::WindowNew(None)),
    ("window.next", Command::WindowNext),
    ("window.previous", Command::WindowPrevious),
    ("window.last", Command::WindowLast),
    ("window.rename", Command::WindowRename(None)),
    ("window.move-left", Command::WindowMoveLeft),
    ("window.move-right", Command::WindowMoveRight),
    ("window.move-to-session", Command::WindowMoveToSession(None)),
    ("window.list", Command::WindowList),
    ("window.layout-next", Command::WindowLayoutNext),
    ("window.layout-even", Command::WindowLayoutEven),
    ("window.broadcast", Command::WindowBroadcast),
    ("session.list", Command::SessionList),
    ("session.new", Command::SessionNew(None)),
    ("session.rename", Command::SessionRename(None)),
    ("session.detach", Command::SessionDetach),
    ("session.close", Command::SessionClose(None)),
    ("copy.enter", Command::CopyEnter),
    ("copy.last-output", Command::CopyLastOutput),
    ("copy.left", Command::Copy(CopyCommand::Left)),
    ("copy.down", Command::Copy(CopyCommand::Down)),
    ("copy.up", Command::Copy(CopyCommand::Up)),
    ("copy.right", Command::Copy(CopyCommand::Right)),
    ("copy.word-next", Command::Copy(CopyCommand::WordNext)),
    ("copy.word-back", Command::Copy(CopyCommand::WordBack)),
    ("copy.word-end", Command::Copy(CopyCommand::WordEnd)),
    ("copy.line-start", Command::Copy(CopyCommand::LineStart)),
    (
        "copy.line-first-char",
        Command::Copy(CopyCommand::LineFirstChar),
    ),
    ("copy.line-end", Command::Copy(CopyCommand::LineEnd)),
    ("copy.top", Command::Copy(CopyCommand::Top)),
    ("copy.bottom", Command::Copy(CopyCommand::Bottom)),
    ("copy.half-page-up", Command::Copy(CopyCommand::HalfPageUp)),
    (
        "copy.half-page-down",
        Command::Copy(CopyCommand::HalfPageDown),
    ),
    ("copy.page-up", Command::Copy(CopyCommand::PageUp)),
    ("copy.page-down", Command::Copy(CopyCommand::PageDown)),
    (
        "copy.search-forward",
        Command::Copy(CopyCommand::SearchForward),
    ),
    (
        "copy.search-backward",
        Command::Copy(CopyCommand::SearchBackward),
    ),
    ("copy.search-next", Command::Copy(CopyCommand::SearchNext)),
    (
        "copy.search-previous",
        Command::Copy(CopyCommand::SearchPrevious),
    ),
    ("copy.select-char", Command::Copy(CopyCommand::SelectChar)),
    ("copy.select-line", Command::Copy(CopyCommand::SelectLine)),
    (
        "copy.rectangle-toggle",
        Command::Copy(CopyCommand::RectangleToggle),
    ),
    ("copy.yank", Command::Copy(CopyCommand::Yank)),
    ("copy.yank-stay", Command::Copy(CopyCommand::YankStay)),
    ("copy.open-link", Command::Copy(CopyCommand::OpenLink)),
    ("copy.jump", Command::Copy(CopyCommand::Jump)),
    (
        "copy.prompt-previous",
        Command::Copy(CopyCommand::PromptPrevious),
    ),
    ("copy.prompt-next", Command::Copy(CopyCommand::PromptNext)),
    (
        "copy.select-output",
        Command::Copy(CopyCommand::SelectOutput),
    ),
    ("copy.cancel", Command::Copy(CopyCommand::Cancel)),
    ("copy.exit", Command::Copy(CopyCommand::Exit)),
    ("list.up", Command::List(ListCommand::Up)),
    ("list.down", Command::List(ListCommand::Down)),
    ("list.select", Command::List(ListCommand::Select)),
    ("list.cancel", Command::List(ListCommand::Cancel)),
    (
        "list.filter-delete",
        Command::List(ListCommand::FilterDelete),
    ),
    ("list.filter-clear", Command::List(ListCommand::FilterClear)),
    ("list.left", Command::List(ListCommand::Left)),
    ("list.right", Command::List(ListCommand::Right)),
    ("list.lift", Command::List(ListCommand::Lift)),
    ("list.clear", Command::List(ListCommand::Clear)),
    ("list.new", Command::List(ListCommand::New)),
    ("list.copy", Command::List(ListCommand::Copy)),
    ("buffer.list", Command::BufferList),
    ("popup.close", Command::PopupClose),
    ("notification.next", Command::NotificationNext),
    ("notification.list", Command::NotificationList),
    ("notification.clear", Command::NotificationClear),
    ("notification.clear-all", Command::NotificationClearAll),
    ("tree.open", Command::TreeOpen),
    ("pane.move", Command::PaneMove),
    ("window.move", Command::WindowMove),
    ("keys.list", Command::KeysList),
    ("command.list", Command::Palette),
    ("arcade.lock", Command::ArcadeLock),
    ("arcade.reload-config", Command::ArcadeReloadConfig),
    ("arcade.redraw", Command::ArcadeRedraw),
];

/// Commands that take an argument, and so are not in [`NAMES`] with a plain form.
#[cfg_attr(not(test), allow(dead_code))] // the configuration file checks names with it
const WITH_ARGUMENT: &[&str] = &[
    "window.select",
    "session.switch",
    "popup.open",
    "popup.toggle",
];

/// Whether `name` is a command of the key and configuration surface.
#[cfg_attr(not(test), allow(dead_code))] // the configuration file checks names with it
pub fn is_known(name: &str) -> bool {
    NAMES.iter().any(|(n, _)| *n == name) || WITH_ARGUMENT.contains(&name)
}

/// Every name, for listings and for suggesting a near match.
#[cfg_attr(not(test), allow(dead_code))] // the configuration file suggests near matches with it
pub fn all_names() -> impl Iterator<Item = &'static str> {
    NAMES
        .iter()
        .map(|(n, _)| *n)
        .chain(WITH_ARGUMENT.iter().copied())
}

/// Make the command a name and its arguments stand for.
pub fn parse(name: &str, args: &[String]) -> Result<Command, String> {
    let optional = || args.first().cloned();
    match name {
        "window.select" => {
            let number = args
                .first()
                .ok_or_else(|| "window.select needs a window number".to_string())?;
            let number: usize = number
                .parse()
                .map_err(|_| format!("not a window number: {number}"))?;
            Ok(Command::WindowSelect(number))
        }
        "session.switch" => args
            .first()
            .cloned()
            .map(Command::SessionSwitch)
            .ok_or_else(|| "session.switch needs a session name".to_string()),
        "popup.open" => Ok(Command::PopupOpen(args.to_vec())),
        "popup.toggle" => Ok(Command::PopupToggle(args.to_vec())),
        "window.new" => Ok(Command::WindowNew(optional())),
        "window.rename" => Ok(Command::WindowRename(optional())),
        "window.move-to-session" => Ok(Command::WindowMoveToSession(optional())),
        "session.new" => Ok(Command::SessionNew(optional())),
        "session.rename" => Ok(Command::SessionRename(optional())),
        "session.close" => Ok(Command::SessionClose(optional())),
        other => NAMES
            .iter()
            .find(|(n, _)| *n == other)
            .map(|(_, c)| c.clone())
            .ok_or_else(|| format!("unknown command: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_parses_and_unknown_ones_do_not() {
        for name in all_names() {
            assert!(is_known(name));
            let args = if name == "window.select" {
                vec!["1".to_string()]
            } else if name == "session.switch" {
                vec!["a".to_string()]
            } else {
                Vec::new()
            };
            assert!(parse(name, &args).is_ok(), "{name}");
        }
        assert!(parse("pane.fly", &[]).is_err());
        assert!(!is_known("pane.fly"));
        assert!(parse("window.select", &[]).is_err());
        assert!(parse("window.select", &["x".to_string()]).is_err());
        assert_eq!(
            parse("window.select", &["3".to_string()]),
            Ok(Command::WindowSelect(3))
        );
        assert_eq!(
            parse("window.rename", &["tên".to_string()]),
            Ok(Command::WindowRename(Some("tên".to_string())))
        );
    }

    #[test]
    fn names_are_unique() {
        let mut names: Vec<&str> = all_names().collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }
}
