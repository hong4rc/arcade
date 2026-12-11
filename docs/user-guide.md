# Arcade user guide

This guide describes what the current build does. It opens with a tour for a first try; sections 1 to 5 are the reference, and section 6 lists what is not built yet.

| Looking for | Go to |
|---|---|
| A first try, and why Arcade works the way it does | [Start here](#start-here-a-ten-minute-tour) |
| Installing from source, the paths Arcade uses | [1. Building and running](#1-building-and-running) (skip it if you installed with Homebrew) |
| The `arcade` commands you type in a shell | [2. Commands in the terminal](#2-commands-in-the-terminal) |
| A key: panes, windows, copy mode, lists, the tree | [3. Default keys](#3-default-keys) |
| A setting, or changing a key | [4. Configuration file](#4-configuration-file) |
| Notifications, the mouse, the clipboard, names and titles, upgrading | [5. Good to know](#5-good-to-know) |
| Something that is missing | [6. Not built yet](#6-not-built-yet) |

## Start here: a ten-minute tour

Read this first if you have never used Arcade. It tries one of everything in a throwaway copy, so it cannot disturb sessions you already have. The rest of the guide is the reference.

**A throwaway Arcade.** A socket of its own means a daemon of its own, and `ARCADE_CONFIG` names a configuration file of its own (a file that does not exist means every default):

```
mkdir -m 700 ~/arcade-try
export ARCADE_SOCKET=~/arcade-try/try.sock ARCADE_CONFIG=~/arcade-try/config.toml
arcade new -s try
```

When you are done: `arcade kill-server`, then delete `~/arcade-try` and close that shell (or `unset ARCADE_SOCKET ARCADE_CONFIG`).

**The prefix.** Almost every command is the prefix, let go, then one key. The default prefix is `Ctrl+m`.

> **Inside tmux, or in a terminal other than Ghostty or kitty?** There `Ctrl+m` is the same as `Enter` and cannot open anything (section 5.2). Before `arcade new`, create the file `~/arcade-try/config.toml` with these two lines, and read "prefix" below as `Ctrl+b` (if the tmux you are inside uses `Ctrl+b` itself, write another key, for example `ctrl+g`):
>
> ```
> [keys]
> prefix = "ctrl+b"
> ```
>
> Arcade will also show one line such as `15 key bindings cannot work here (first: ctrl+alt+,)`. It is harmless: it counts the default keys that such a terminal cannot send (section 5.11), and every key of this tour works without them.

| Step | Do | What you should see |
|---|---|---|
| 1 | prefix, `\|` then prefix, `-` | The pane splits to the right, then downwards. Three shells |
| 2 | prefix, an arrow key (or `h` `j` `k` `l`) | The focus moves to the pane on that side |
| 3 | prefix, `z` and again | The pane fills the window, then goes back; the tab says `[Z]` meanwhile |
| 4 | prefix, `c`, then prefix, `1` | A second window, named after its directory, then back to the first. A click on a tab does the same |
| 5 | run `seq 1 200`, then prefix, `[` | Copy mode: the arrows move a cursor through the history, and `[above/history]` at the top right says where you are |
| 6 | `v`, move, `y` | The selection is copied to the clipboard and copy mode ends. `q` or `Enter` leaves without copying; `Esc` drops the selection first |
| 7 | in another pane: `sleep 3; arcade notify --class input --message hello`, then go to a different window | After three seconds the tab of the first window carries a mark: a program there wants you. Prefix, `a` lists the notifications |
| 8 | prefix, `t` | The tree of sessions, windows and panes; `Enter` jumps to the line you are on |
| 9 | prefix, `?` and prefix, `:` | The list of every key, and the list of every command by name with a filter |
| 10 | prefix, `d`, then `arcade` | You are back in the shell you started from while the session keeps running; `arcade` brings it back as it was |

**The ideas behind it.** These explain most of the choices in the reference:

- A session lives in a background process (the daemon), not in the terminal window, so closing the window loses nothing; `arcade upgrade` even changes the daemon to a new version without ending the programs in the panes (section 5.13).
- A key after the prefix runs once and then your typing goes to the program again, so a letter is never swallowed by Arcade (section 3.1).
- Arcade does not draw over your panes on its own: hints, messages and states (`PREFIX`, `COPY`, `VISUAL`) are words on the status bar.
- **Messages, questions and prompts stand at the right end of the status bar.** The session label, the tabs and the counter stay where they are: a message (or news such as `config reloaded`) is painted over the right end of the bar, covering whatever is under it for as long as it shows, and the cells under it come back as they were when it goes; nothing is laid out again and the panes are not resized. A question or a prompt that you type into is different: it takes its room, so the tabs give up room (names are cut, then tabs hide behind the `‹` and `›` markers) while it is open, and take it back when it goes. A message is one piece in the style of the bar (a pill with round ends when `tab-style` is `"pill"`, a block when it is `"flat"`): a small coloured block (green with `●` for news, red with `✗` for an error, yellow for a question or a prompt, the yellow of `PREFIX`) and the text on the grey of a tab's name. It is never wider than half of the screen; a longer text is cut at its end with `…`, so an error keeps its start and its line number. The whole text of a configuration error is what `arcade config check` prints. `PREFIX`, `LOCK` and `RECORDING KEYS` are pieces of the same style at the far right, in the same yellow as a question (`COPY` words in mauve for a selection); a message is painted over them, since it stands at the far right and keeps to half of the screen; the word is back when the message goes. A prompt (`Window name: `, `Close this pane? (y/n) `) is the same piece with its label on the coloured block and what you type after it; when the text is longer than the room it scrolls so that the end, where the cursor is, stays visible. The line of key hints (`[keys] hint`) is the exception: it is made to fit the whole width and takes the whole bar. Only a list that you open yourself (keys, commands, sessions, windows, the tree, notifications) is a box over the panes, and it goes away with `Esc`.
- **The pane you are in is told by its edges.** The lines between panes (dividers) are drawn in a quiet grey, and those next to the pane that has the focus in the focus colour, the accent mauve of the bar (bold): every line cell that touches the pane, along the whole of each of its edges, with the corner and the cell where another line joins at its ends. When two panes face each other over a line, and neither of them touches any other line, colouring each pane's whole edge would colour the same cells for both, so the line is coloured on the half that belongs to the pane with the focus: the upper half (or the left half) for the pane before the line, the lower half (the right half) for the pane after it. In every other case the whole stretch of the line along the pane in focus is coloured. A pane that is shown but not in focus and carries a notification (any class) or the mark of a command that ended is told the same way, in the colour of its state (the colour of its mark on the tab), by the same rules, including the half of a line between two panes; where a cell would belong to both the pane in focus and a notified pane, the notified pane's colour wins. A window of one pane has no line to colour; a zoomed pane has a frame of its own in the focus colour (section 5.27).
- Copying is always a deliberate key (`y`). `Enter`, a mouse release (unless `[mouse] copy-on-release` is on) and `Esc` never copy.
- A window is named once, after the directory it was made in, and keeps that name until you rename it, so tabs do not change under your eyes; what a tab shows is a setting (section 5.3).
- A pane that needs you says so with one mark of one cell, wherever it is drawn (section 5.8).
- The default prefix is `Ctrl+m` because no program in a pane uses that key: to a program it has always been the same as `Enter`. A prefix such as `Ctrl+b` takes a key away from the shell, Vim and `less`. The price is that it needs a terminal with the kitty keyboard protocol; one line of configuration changes it (section 5.2).
- A notification of the class `info` ("something finished") goes away when you look at its pane, because seeing it is all it asked for; a glance at a window counts for every pane the window shows, but for a pane you are not in it lasts 3 seconds (section 5.8). The classes `input`, `approval` and `error` ask you to do something, so they stay until you type into the pane (section 5.8).
- Nothing in Arcade is specific to one program in a pane. Programs talk to it through standard terminal sequences and through `arcade notify`.

## 1. Building and running

The first time on a new machine:

```
./scripts/fetch-zig.sh
cargo build --release
```

The first command downloads Zig 0.17 into `.tools/zig` inside the repository (it installs nothing on the machine). The second produces `target/release/arcade`. Copy that file into a directory on your `PATH` if you want to type `arcade` anywhere.

To run, type `arcade`. If no daemon is running yet, the command starts one in the background.

**Switching to a new build.** An old daemon keeps running the old code. Run `arcade upgrade` and the daemon continues as the new program without ending any session (see 5.13). Only a daemon older than that feature, or one with a different protocol (`arcade` then says "version mismatch"), needs `arcade kill-server` (this closes every session) before you run `arcade` again.

Default paths:

| Thing | Path |
|---|---|
| Socket | `$XDG_RUNTIME_DIR/arcade/default.sock`; without that variable, `$TMPDIR/arcade-<uid>/default.sock` (without `TMPDIR`, `/tmp/arcade-<uid>/default.sock`) |
| Configuration file | `~/.config/arcade/config.toml`, or the path in the `ARCADE_CONFIG` variable |

The option `--socket <path>`, placed first on the command line, uses another socket, which means another daemon, fully separate from the default one.

## 2. Commands in the terminal

| Command | What it does |
|---|---|
| `arcade` | Enter the most recently used session; create one if there is none |
| `arcade new [-d] [-s <name>] [<command>...]` | Create a session and enter it. `-d`: create without entering. `<command>`: the program that runs in the first pane (the shell by default) |
| `arcade attach [-t <session>]` | Enter a session |
| `arcade ls` | List the sessions |
| `arcade kill-session [-t <session>]` | Close a session |
| `arcade upgrade [--force] [--restart] [<program>]` | Make the running daemon continue as a newer `arcade` (the program you ran, or the file you give) without ending any session or program (see 5.13) |
| `arcade kill-server` | Stop the daemon and every session |
| `arcade list-panes [-s <session>] [-t <window>] [--json]` | One line per pane, with tab separated fields: pane number (the one `arcade notify list` prints), session, window number, window name, position in the window, size, title, the program in the foreground, `*` for the pane in focus of its window, and a last column with `dead:<code>` when its program ended and the pane stayed (section 5.21) and `popup` for a popup. `-s` and `-t` narrow it down; `--json` is for scripts. It only reads (section 5.16) |
| `arcade send-keys [-t <pane>] [-l \| -H \| --paste] [-N <times>] [--stdin] <key or text>...` | Type into a pane the way the keyboard does: key names (`Enter`, `Tab`, `Escape`, `Up`, `F5`, `C-c`, `M-x`, `S-Tab`, in any case, also `ctrl+c`) or text. Section 5.16 |
| `arcade capture-pane [-t <pane>] [-p] [-S <line>] [-E <line>] [-J] [-N] [-e] [-a]` | Print the text of a pane: the screen and the history, also of a window that is not shown and of a session nobody is attached to. Section 5.16 |
| `arcade wait-for [-S \| -L \| -U] <channel>` | Wait for a signal on a channel, send one (`-S`), take a lock (`-L`) or let it go (`-U`), as `tmux wait-for` does. Section 5.16 |
| `arcade wait [-t <pane>] <condition> [--timeout <time>] [--follow] [--fresh] [--ready]` | Wait until a pane does something, then exit 0: `--output <regex>`, `--screen <regex>`, `--notify [<class>]`, `--idle <time>` or `--exit`. Section 5.16 |
| `arcade new-window [-t <session>] [-n <name>] [-c <dir>] [-d] [-R] [-P [-F <format>]] [<command>...]` | Make a window in a session. It is shown, unless `-d`. `-P` prints the number of its pane (or what `-F` says). `-R` keeps the pane when its program ends (section 5.21). Section 5.17 |
| `arcade split-window [-t <pane>] [-h \| -v] [-l <size>] [-c <dir>] [-d] [-R] [-P [-F <format>]] [<command>...]` | Split a pane: `-h` side by side, `-v` (the default) one above the other; `-l` is the size of the new pane, in cells or a percentage such as `30%`. The new pane takes the focus, unless `-d` |
| `arcade respawn-pane [-t <pane>] [-k] [-c <dir>] [<command>...]`, `respawn-window [-t <window>] [-k] [-c <dir>] [<command>...]` | Start the program of a pane (or of every pane of a window) again, in the same pane with the same number. The old command runs unless one is given. A program that still runs is ended first only with `-k`. Section 5.21 |
| `arcade select-pane [-t <pane>]`, `select-window [-t <window>]` | Give a pane the focus of its window; show a window |
| `arcade rename-window [-t <window>] <name>`, `rename-session [-t <session>] <name>` | Rename (an empty window name gives the naming back to the automatic rule) |
| `arcade kill-pane [-t <pane>]`, `kill-window [-t <window>]` | Close a pane or every pane of a window, as the key does |
| `arcade resize-pane [-t <pane>] [-x <cols>] [-y <rows>] [-L\|-R\|-U\|-D [<cells>]] [-Z]` | Set the size of a pane, move its divider, or zoom it (`-Z` toggles) |
| `arcade list-sessions [--json]`, `list-windows [-t <session>] [--json]` | One line per session (name, windows, panes, `attached`), or per window (session, number, name, panes, `*` for the one shown) |
| `arcade display-message -p [-t <pane>] <format>` | Print a format filled in for a pane: `{session}`, `{number}` and `{name}` (of its window), `{title}`, `{program}`, `{directory}` (the whole path), `{pane}`, `{size}` |
| `arcade list-buffers [--json]`, `show-buffer [-b <name>]`, `set-buffer [-b <name>] [-a] [--stdin \| <text>]`, `delete-buffer [-b <name>]`, `paste-buffer [-t <pane>] [-b <name>] [-p] [-r] [-d]` | The buffers every copy makes, named as tmux's (section 5.23): list them (`buffer0003: 12 bytes: "start of the text"`), print one, make one (`-a` adds to one), delete one, and type one into a pane. At most 50 buffers, each at most 4 MiB |
| `arcade popup [-t <pane>] [-w <width>] [-h <height>] [-x <column>] [-y <row>] [-d <dir>] [-T <title>] [-E] [-P] [<command>...]` | A floating pane over the window of a pane, with a frame and a title, that takes the keys and the mouse until it is closed. `-w` and `-h` are cells or a percentage (50% each by default), `-x` and `-y` cells (centred by default). `-E` closes it when the command ends; without `-E` it closes when the command succeeded and stays when it failed. It comes back at once; `-P` prints the number of its pane. Section 5.24 |
| `arcade pipe-pane [-t <pane>] [-o] [<shell command>]` | Send a copy of everything the pane prints to a command (run by `/bin/sh -c`, in the pane's directory, with `ARCADE` and `ARCADE_PANE` set; its own output is thrown away). No command stops the copy. A new command replaces the old one; `-o` closes a running one instead, so one key turns it on and off. The tab of the window shows `[P]` while it runs. Section 5.21 |
| `arcade show-environment [-t <session>] [-s]` | Print the variables of `[environment] update` as the session has them now (`NAME=value`, or `-NAME` when it has none). `-s` prints shell commands instead: `eval "$(arcade show-environment -s)"` refreshes an old shell. Section 5.18 |
| `arcade notify list [--json]` | Print the notifications that wait, one per line: session, window number and name, pane, class, source, time waited, message (nothing, and exit 0, when none wait; `--json` for scripts). It only reads (section 5.9) |
| `arcade run <command> [<argument>...]` | Run a named command (for example `session.detach`), meant for scripts. `arcade run session.new [<name>]` makes a session in the directory of the pane it is run from (a script with no pane: the directory of the session in use) and, when run inside an Arcade pane, switches that screen to it, as `arcade new` does; from a script outside Arcade it only makes it |
| `arcade config check [--host kitty\|legacy] [<file>]` | Check a configuration file and list its errors, then the bindings that cannot work on the terminal (see 5.11), without a daemon |
| `arcade keys list [--host kitty\|legacy] [<file>]` | Print every key binding in force, table by table, with where it comes from (`default` or `config`), then the bindings that cannot work. Reads the file only, so it needs no daemon and gives the same text every time |
| `arcade keys test [<file>]` | Show, for each key you press, the name Arcade receives, its bytes and what it does in each table. `Ctrl+C` quits and the terminal is given back as it was |
| `arcade keys stray` | A diagnostic: how many times the daemon wrote to a pane, for a key, bytes that no key stands for (bytes that are not text, or a control byte for a plain letter), and the latest few: when, which pane, the keyboard flags of the pane, the bytes the host terminal sent for that one key, and the bytes written, in hexadecimal. It keeps nothing of what is typed otherwise, and says `no stray key bytes` when there were none. Run it right after a key came out wrong |
| `arcade window log` | A diagnostic: the latest 20 changes of the window shown in each session, and each time the host terminal lost or gained the focus, newest first, with the seconds since the daemon started, the window numbers and the reason: a key (`key ctrl+alt+1`, or `prefix then 1` after the prefix), a click on the bar with its column, a command (`command window.select`, also from `arcade run`), the window list, the tree, a notification jump, or a window that left the session. It also has one line each time a new shell (new window, split, new session) is told where to start: the directory read from the pane it was made from, or, when the system would not say, the reason and the directory used instead. Only key names and directories are kept, never typed text |

**When typed inside an Arcade pane** (Arcade sets the variables `ARCADE` and `ARCADE_PANE`): `arcade new` and `arcade attach` do not nest an Arcade inside Arcade. They switch the screen you are looking at to the other session. `arcade new -d` still only creates a session and changes nothing. Plain `arcade` (and any other way that would attach) does nothing there: it prints `already inside Arcade` and exits with code 1, because attaching would draw Arcade inside the pane it runs in and throw out the client that is already there. The daemon refuses such an attach too. An Arcade of another socket (`--socket` or `ARCADE_SOCKET` set to a different path) is real nesting and still attaches.

## 3. Default keys

There are two ways to give a command. The **prefix** is pressing `Ctrl+m` and letting go, then pressing one key. The **direct layer** is holding `Ctrl+Alt` together with a key, without the prefix.

The four default movement keys are `h` (left), `j` (down), `k` (up), `l` (right), and the four arrow keys always work alongside them. Change them with the `nav` key (section 4). In the tables below, "movement key" means these keys.

### 3.1 After the prefix (Ctrl+m)

**One key, then back to typing.** After the prefix, a key pressed on its own (`h`) runs its command once and the table closes: whatever you type next goes to the program in the pane, so a letter is never eaten. `Esc` right after the prefix closes the table without doing anything. The word `PREFIX` at the right end of the status bar shows that the prefix is waiting; the bar is otherwise unchanged.

**Holding Ctrl to repeat.** To run several commands in a row, keep **Ctrl** (the modifier of the prefix) held down after the prefix and press the keys with it:

- `Ctrl+h` moves focus left as `h` does, `Ctrl+Shift+h` is `H` (resize), and so on, for any command in the table, as many times as you like and with no time limit.
- Let go of Ctrl and the next key goes to the pane as ordinary typing; it is not lost.
- A key that means nothing is passed over while you hold on.
- Pressing the prefix key itself sends it to the program (with the default prefix, `Ctrl+m` while holding Ctrl sends it on and closes the table).
- This needs a prefix with a modifier and a terminal that can tell Ctrl keys apart. With a prefix such as `f12`, or on a terminal with old key codes (section 5.11), each command needs its own prefix.

**A line of hints, if you want one.** Set `[keys] hint = true` in the configuration file and reload (prefix, then `r`):

- Half a second after the prefix, when nothing else was pressed, the status bar is replaced by one line of hints taken from the key table in force, for example `| - split  hjkl focus  HJKL size  c new  1-9 win  t tree  a notes  z zoom  [ copy  ? all keys`. While Ctrl is held the line shows at once and stays.
- Pressing a key brings the bar back and the action runs as usual.
- A line that is too narrow is cut from the end but always keeps `? all keys`. Rebinding a key changes the line. With `[status] position = "off"` there is no bar and so no hint.
- The full list of keys is always at the prefix and `?` (section 3.4), whatever `hint` says.
- The line that appears while a pane swap waits for its direction (prefix, then `S`) is not a hint: it shows whatever `hint` says, because the swap is waiting for that answer.

| Key | Action |
|---|---|
| movement key | Move focus to the pane in that direction |
| Shift + movement key (for example `H`) | Resize the pane in that direction |
| `S` then a movement key (letter or arrow) | Swap the current pane with its neighbour in that direction; focus follows the pane. While `S` waits for the direction the status bar says so; `Esc` cancels. With no neighbour, a message shows on the status bar. Holding Ctrl: `Ctrl+Shift+s`, then `Ctrl+h`, and again |
| `\|` | Split the pane to the right |
| `-` | Split the pane downwards |
| `;` | Go back to the previous pane |
| `z` | Zoom or unzoom the pane: it has the window inside a frame in the focus colour with `zoom` on its top edge (section 5.27) |
| `Z` | Zen mode: the status bar, the dividers and the frames go and the focused pane fills the whole terminal; again to bring them back (section 5.27). The command is `pane.zen` |
| `Q` | Show a large number over every pane of the window, for `[panes] display-time` (2 seconds by default); the key of a number goes to that pane, any other key just closes the numbers (section 5.22). The command is `pane.display-numbers` |
| `o` | Copy one line about the pane in focus to the clipboard, the way copy mode does, to paste to whoever traces a problem: `arcade 0.1.5 · session "main work" · window 1 "everfit-api" · pane 147 "title" · at 8272.0 s` (the Arcade version, the session, the window number and name, the pane number that `arcade notify list` prints, the pane's title, and the seconds since the daemon started, the clock of `arcade window log`). No environment and no screen contents are in it. The command is `pane.copy-info`; it is also in the command list |
| `x` | Close the pane. The status bar asks `Close this pane? (y/n)` first: `y` closes it, any other key leaves it. The question is always asked; no setting turns it off |
| `Space` | Next layout, in a cycle: panes side by side with equal widths, stacked with equal heights, one main pane on the left (the first pane, 60 percent of the width) with the others stacked on the right |
| `=` | Make the panes equal in size (the way of splitting stays; panes along the same axis differ by at most one cell) |
| `B` | Broadcast: what you type into the pane in focus goes to every pane of the window, until you press it again (section 5.26). The command is `window.broadcast` |
| `!` | Break the current pane out into a window of its own, right after this window; with only one pane, a message shows on the status bar |
| `c` | New window |
| `1` to `9` | Select the window by number |
| `Tab` | Go back to the previous window |
| `u` | Next window |
| `y` | Previous window |
| `<` | Move the window to the left |
| `>` | Move the window to the right |
| `,` | Rename the window |
| `$` | Rename the session |
| `C` | New session: the session is made at once, in the directory of the pane you are in, and shown; the status bar then asks for its name. `Enter` with a name renames it, an empty `Enter` or `Esc` keeps the automatic name, and a name that another session has keeps the prompt open with `Name in use:` in front |
| `s` | List of sessions, in the order they were made; it holds only sessions, so when the filter matches nothing it is empty. A session that holds a notification shows the symbol of its most urgent one after its name, as in the tree and in the counter (`work ■  1 window *`, `go ◆  1 window`); one with nothing to say shows nothing extra. `+` makes a session and shows it, then asks for its name as `C` does, starting from what you typed to filter; the `+` is not typed into the filter here (in the other lists it is). The key line of the list says `+ new session`; the key is `list.new` in `[keys.list]` and can be rebound |
| `w` | List of the windows of this session; type to filter by name, `Enter` to go there. A window that holds a notification shows the symbol of its most urgent one after its name, the same as on its tab and in the tree (`arcade ■  #1 *`); a window with nothing to say shows nothing extra |
| `t` | Tree of sessions, windows and panes: look and jump (section 3.5) |
| `m` | Lift the current pane to put it down somewhere else (section 3.5). `m` used to move a window to another session; the command `window.move-to-session` is still in the command palette (`:`) but has no default key |
| `M` | Lift the current window to put it down somewhere else (section 3.5) |
| `a` | List of the notifications (section 5.8) |
| `A` | Clear every notification |
| `q` | Clear the notification of the pane you are in |
| `[` | Enter copy mode |
| `]` | Paste the newest buffer into the pane |
| `P` | Close the popup over the window, shown or hidden, and end what runs in it (section 5.24). The command is `popup.close` |
| `.` | Show or hide a shell in a popup over the window (section 5.24): it opens one when the window has none, hides it when it is shown (what runs in it goes on, and the tab shows `[H]`), and shows it again as it was. The command is `popup.toggle` |
| `b` | List of the buffers, newest first: `Enter` pastes the chosen one, `Delete` takes it away, `Ctrl+y` copies it out to the clipboard (section 5.23). The command is `buffer.list` |
| `:` | Command palette: every named command, each line with the keys bound to it; type to filter, `Enter` to run (a command that needs a number or a name asks on the prompt line) |
| `?` | List of the keys that exist |
| `d` | Detach from the session |
| `g` | Lock Arcade. Unlocking is `Ctrl+Alt+g`, not this key (see 5.1) |
| `r` | Reload the configuration file |
| `R` | Redraw the whole screen |

### 3.2 Direct layer (Ctrl+Alt)

| Key | Action |
|---|---|
| `Ctrl+Alt` + movement key | Move focus to the pane in that direction |
| `Ctrl+Alt+Shift` + movement key | Resize the pane |
| `Ctrl+Alt` + `1` to `9` | Select the window by number |
| `Ctrl+Alt` + `,` | Previous window |
| `Ctrl+Alt` + `.` | Next window |
| `Ctrl+Alt` + `o` | Go back to the previous pane |
| `Ctrl+Alt` + `g` | Lock or unlock Arcade |
| `Ctrl+Alt` + `a` | Go to the pane whose notification is the most urgent; press again for the next one (section 5.8) |

These keys do not repeat: hold the modifier and press again.

### 3.3 Copy mode (enter with the prefix, then `[`)

| Key | Action |
|---|---|
| movement key | Left, down, up, right |
| `w` / `b` / `e` | Next word / previous word / end of word |
| `0` / `^` / `$` | Start of line / first non-blank character / end of line |
| `g` / `G` | Start / end of all the content |
| `Ctrl+u` / `Ctrl+d` | Half a page up / down |
| `Ctrl+b` / `Ctrl+f`, `PageUp` / `PageDown` | A whole page up / down |
| `/` / `?` | Search forward / backward |
| `n` / `N` | Next / previous search result |
| `v` / `V` | Start selecting by character / by line. The same key again drops the selection; the other one keeps the starting point and changes the kind (`V` after `v` takes whole rows from the starting row to the cursor row, `v` after `V` goes back to characters) |
| `Ctrl+v` (`copy.rectangle-toggle`) | Select a rectangle: the cells between the columns of the starting point and of the cursor, over all the rows between them (see "Rectangle selection" below). With a selection of another kind it keeps the starting point and makes it a rectangle; again, it goes back to a selection by character; with no selection it starts one |
| `y` | Copy the selection and leave (`Enter` does nothing in copy mode, so it cannot copy by accident; bind it in `[keys.copy]` if you want it to) |
| `Y` | Copy the selection and stay in copy mode |
| `o` | Open the link under the cursor (see "Links" below); copy mode goes on |
| `s` | Jump: type what to go to, then the label of the match (see "Jump" below) |
| `[` / `]` | Move the cursor to the previous / next shell prompt (see "Commands and their output" below) |
| `O` | Select the output of the command the cursor is in; again, the output of the one before (see below) |
| `q`, `Enter` | Leave (nothing is copied; with a selection too) |
| `Esc` | Cancel (drop the selection, or leave if nothing is selected) |

**Rectangle selection.** `Ctrl+v` (the command `copy.rectangle-toggle`, which you can bind to another key in `[keys.copy]`) selects a rectangle, as tmux does with `rectangle-toggle`: the cells between the column of the starting point and the column of the cursor, whichever is left, on every row from the starting row to the cursor row. The copy has one line per row, even where the terminal had broken one long line over several rows, and the spaces at the end of each row are left off. A character that takes two columns (Chinese, Japanese, many emoji) is taken whole when its first column is inside the rectangle; one that is cut in two by the left edge is left out, and it is not drawn half selected. Moving the cursor, searching and jumping change the rectangle as they change any selection. `Ctrl+v` works only inside copy mode.

**Where you are in the history.** A pane in copy mode (also when the wheel scrolled it) shows `[above/history]` at the right end of its first row, as tmux does: how many lines the view is above the bottom, over how many lines of history there are. At the bottom of copy mode it says `[0/<history>]`, so the mark does not come and go while you move; at the top of the history both numbers are the same. Each scrolled pane has its own mark. It is drawn over the view only: it is never selected, copied, searched, or counted by a jump, and a pane too narrow for it shows none. It is drawn again only when a number changes, and it costs nothing while a pane is at the bottom outside copy mode. `[scrollback] show-position = false` turns it off. A pane that is out of focus and wears the mark of a notification (section 5.8) keeps that last cell for it, and the position mark ends one cell before.

**Which command printed what you see.** When the view starts inside the output of a command whose prompt is above the view (a long output you scrolled into), the first row of the pane names that command: ` ❯ cargo test --all`, bold on a grey row that covers the whole first row, so the output under it does not show through, with `[above/history]` still at its right end. Only what you typed is shown, not the prompt; a command typed over several rows is joined into one line, and one too long for the row is cut with `…`. It needs the shell prompt marks of section 5.15 (a pane without them never shows it), it is not shown on a full-screen program, while the prompt itself is in the view, or while the copy mode cursor is on the first row (that row then shows its own text, so you can read and select it). Like the position mark it is drawn over the view only and is never selected or copied. Finding the command takes about 2.5 ms over an output of 49,000 lines. `[scrollback] sticky-command = false` turns it off.

**Which state copy mode is in.** The word at the right end of the status bar says it: `COPY` while you only move, `VISUAL` while a selection by character is active, `V-LINE` while a selection by line is active, `V-BLOCK` while a rectangle is active, and `JUMP` followed by what you typed while a jump is open.

**Colours in copy mode.** Copy mode uses the same Catppuccin Frappe colours as the status bar, not the 16 colours of your terminal's theme: a selection and the cells a search finds are dark text on sapphire, the `[above/history]` mark and the cells a jump matches are dark text on yellow (as the bar's questions are), and the label of a jump match is bold dark text on red. Each reads at a contrast of 4.5 or more.

**Jump.** `s` opens a jump (as the flash plugin does in Neovim). Type the characters to go to: every match on the rows you see is highlighted, and each match gets a one-letter label drawn on the character right after it. Type a label to move the cursor to the start of that match; the jump ends. More typing narrows the matches. A label letter is never a character that could continue a match, so a key is either a label or more text to look for, never both. A lower case search matches both cases; an upper case letter makes it exact. With more matches than labels (26 letters), the matches nearest to the cursor get them and the others stay highlighted until you type more. `Enter` goes to the first match after the cursor (wrapping to the first), `Backspace` takes the last character back, `Esc` cancels and puts the cursor and the view back. If a selection is active (`v` or `V`), the jump moves the cursor and the selection stretches to it, with its starting point where it was; with no selection, the jump only moves. Example: to copy from here to the word `deploy` farther down, press `v`, `s`, type `deploy`, type the label shown after it, then `y`.

**Commands and their output.** If the shell tells Arcade where its prompts and the output of each command are (the shell prompt marks, section 5.15), copy mode knows the commands. This needs a few lines in your shell's start file, given in section 5.15; until they are there, the keys of this paragraph only answer `no shell prompt marks in this pane`. `[` and `]` move the cursor to the previous and the next prompt. `O` selects, by line, the output of the command the cursor is in: from the first row after the prompt to the row before the next prompt, without the empty rows at the end; with the cursor on a prompt (for example on the last one, where copy mode starts), it selects the output of the command before it, and `O` again goes one command further back. Then `y` copies it. Outside copy mode, the prefix then `Y` copies the output of the last finished command of the pane straight to the clipboard and says how many lines were copied. In a pane with no prompt marks, or showing a full-screen program, these keys only show a message on the status bar. Arcade reads the marks only when you press one of these keys, so nothing is slowed down while output goes by.

**Links.** A program can mark text as a link (the hidden kind, OSC 8, for example what `ls --hyperlink` or many tools print): Arcade passes those links on to the terminal window, so Ghostty can open them (Cmd+click, or Ctrl+Shift+click while Arcade has the mouse). A link whose address holds a control character, a non-ASCII character or a space, or is longer than 2048 bytes, is not passed on and is drawn as plain text. A pane that is scrolled back, or in copy mode, keeps the links of the rows it shows (the same rules apply); the selection and search colours are drawn over a link without breaking it, and the position mark `[above/history]` covers the link under it. So that you can see what can be opened without hovering, the cells of a link that is passed on are drawn with a dotted underline (a cell the program underlined itself keeps the program's underline and its colour; a link that is not passed on is not underlined; the copied text is not changed). `[links] underline = false` turns that off.

The `o` key of copy mode opens the link the cursor is on. It takes first the hidden link of the cell under the cursor; otherwise an address written in the text (`http://`, `https://` or `file://`, in any case) that the cursor is on, also when the terminal broke it over two rows of the pane, and also when a program broke a long address by hand at the width of the pane and went on with it, indented, on the next row (over any number of rows, from any of them). That last join is a guess, so it is strict: the first row must end in an address whose last cell is at or within two cells of the right edge, and the next row must be indentation and then a word that is not a new address and has an address character in it (`/ . ? = & % + - _ #` or a digit); a plain word, a sentence, a list of addresses, a blank row or a table is never joined. The status bar shows the whole address that was opened. A sentence's punctuation at the end of the address (`. , ; : ! ? ' "`, a closing bracket without an opening one, `>`) is not part of it. Only those three kinds of address are opened; for anything else, or when there is no link under the cursor, the status bar says so and nothing else happens. The address is given to the opener as one single argument, never through a shell. The opener is `open` on macOS and `xdg-open` elsewhere, and can be changed with `[links] command` (a list of words, the program first; the address is added at the end), for example `command = ["firefox", "--new-tab"]`.

If your movement keys take over one of the keys above, the displaced key moves: `e` becomes `j`, `n` becomes `k`, `N` becomes `K`. A key with no place to move to has no key (see section 4).

### 3.4 Selection lists (sessions, windows, key list, command palette)

Every list has a filter box on its first line: type letters and only the lines that contain them remain (case does not matter), updating with each key. Because letters go into the filter box, lists do not use letter keys for movement (`h j k l`, or your `nav`).

Sessions in the lists and in the tree are in the order they were made, so a new session comes last.

**Going round.** In every list (sessions, windows, keys, commands, notifications, move-window) and in the tree, Up on the first line goes to the last and Down on the last goes to the first. With a filter on, it goes round among the lines that match. The view scrolls so that the chosen line is in sight. An empty list stays as it is. In the tree the movement stays on the tier of the chosen item (sessions, windows or panes), so it goes round that tier.

**How a list looks.** The lists and the tree use the Catppuccin Frappe colours of the status bar, written as red, green and blue, so they do not follow the 16 colours of your terminal's theme. The panel is darker than the bar (and than a dark terminal), so that it stands apart from what is under it, with a frame in lavender and a bold title in mauve; lines are in the main text colour, and the second thing a line says (the detail after a name such as `1 window`, the keys in the key list, the words of the key line) in a quieter colour. The number of a window in the tree is blue, as the group headings of the key list are. The chosen line is a grey block (`surface0`) with white bold text; its `>` and the ` *` that marks the current item stay, and a state symbol keeps its own colour on it (each reads at a contrast of 3.0 or more there; the other texts at 4.5 or more). The key line at the bottom draws each key (`Up Down`, `Enter`, `Esc`, `+`) in bold mauve and the word after it (`move`, `go`, `close`) in the quiet colour, so `+ new session` and `esc close` read as a key and what it does.

| Key | Action |
|---|---|
| Up arrow or `Ctrl+p` | Up one line; on the first line it goes round to the last |
| Down arrow or `Ctrl+n` | Down one line; on the last line it goes round to the first |
| Letters, digits, punctuation | Typed into the filter box |
| `Backspace` | Delete one character of the filter box |
| `Ctrl+u` | Clear the whole filter box |
| `Enter` | Choose the chosen line (the first line of the filtered result) |
| `Esc` | Close. (When Arcade runs inside tmux, tmux holds `Esc` back for its own `escape-time` before passing it on, so the list closes a moment later; a key typed in that moment still goes to the list) |

The key list (prefix, then `?`) shows one row for each action, in groups with a heading each: Panes, Windows, Sessions, Copy and paste, Notifications, Arcade. A row has the action in words, the keys that run it after the prefix (for example `h, left`), and the keys that run it with no prefix, written without the modifier that the column title names (`With ctrl+alt`: `h, left` there means `ctrl+alt+h` and `ctrl+alt+left`). A column with no key is empty, and an action with no key at all has no row (use the command list, prefix and `:`, for those). The window numbers are one row (`go to window N`, keys `1-9`), and `Enter` on it goes to window 1. The rows show what is bound now, so rebinding, unbinding, adding a key or the `nav` setting changes them. The choice moves from row to row and skips the headings. `Enter` runs the chosen action.

The key list filters by the action, by the command name (`pane.zoom`) and by any key of the row, written as in `arcade keys list` (`ctrl+m h`, `ctrl+alt+g`); a heading whose group has no match disappears. The keys of copy mode and of the lists are not shown until something is typed: they work only inside copy mode or a list, so `Enter` on such a row closes the list and does nothing; `arcade keys list` prints them all. A key that this terminal cannot send (section 5.11) has a `!` after it, and the key line at the bottom says so.

The key list uses most of the screen and keeps a margin. When the screen is wide enough and one column of groups would not fit, the list is drawn in two columns (a group may continue at the top of the second column, where its heading says `(continued)`), so that on a window of 120 columns by 36 rows the whole list fits; otherwise it is one column that scrolls, and the heading of the group of the chosen row stays on top. Too narrow for the columns, the rows are cut with `…`. When the box is too narrow for its key line, the hints that matter least are left out first (`type to filter`, then `up down move`, then `enter run`), so that `esc close` and what `!` means stay.

The box keeps one size and one place for as long as it is open. Its width comes from the widest line any state could show (every line in full, the key line, the title) and its height from the whole list, so typing in the filter box only blanks rows and never moves or resizes the box. A line wider than the box, and the lines below the last row, are cut with an ellipsis (`…`). On a small terminal the box shrinks to fit the screen. The last line of every list says which keys work right now, built from your key table: if you rebind a key in `[keys.list]`, the line shows the new key, and a key you unbind disappears from it.

### 3.5 Tree of sessions, windows and panes: jumping, lifting and putting down

The prefix then `t` opens a tree with three tiers: sessions, the windows inside them, the panes inside those. A window line shows the window's name as the status bar does. A pane line shows the title the program set (or the name of the program the pane started if there is none), then `in <directory>` with the last part of the directory the pane stands in, and `running <program>` when a program other than the first one is in the foreground, for example `zsh in arcade running nvim`. The filter looks at all of that. The place you are in is marked (and the session and window carry a `*`); when the tree opens, the branch that holds that place is open and the other branches are closed. The tree does not update by itself over time; if something disappears while the tree is open, the tree is rebuilt at the next drawing and the choice moves to the nearest item that still exists.

| Key | Action |
|---|---|
| Up arrow or `Ctrl+p` | The previous item of the same tier; past the items of one parent, the last item of the previous parent (that branch opens by itself) |
| Down arrow or `Ctrl+n` | The same in the other direction |
| Right arrow | Go in: from a session to its current window, from a window to its focused pane |
| Left arrow | Step out to the parent item |
| `Enter` | Nothing lifted: jump to the chosen item (change session, select window, focus pane) and close the tree. Something lifted: put it down |
| `Space` | Lift the chosen item (a pane or a window); pressing again on that item puts it down. On a session it only shows a one-line notice |
| `Esc` | Something lifted: put it down, the tree stays open. Nothing lifted: close the tree, and the screen returns exactly as it was |
| Letters, digits, punctuation | Go into the filter box; the tree turns flat, each matching line with its path, for example `work › 2 server › zsh` |

The box has the same fixed size and place as the other lists (section 3.4). It has two lines at the bottom. The first says in words what `Enter` will do (for example `Enter: put pane beside 2 server`), or why `Enter` does nothing (for example `Enter does nothing: nothing matches`). The second is the key line, and it follows what the tree is doing: looking (`up down move  left right close/open  enter go  space lift  type to filter  esc close`), moving something (`up down choose where  enter put down  esc cancel the lift`), or filtering (`up down move  enter go  ctrl+u clear filter  esc close`, without folding and lifting). While something is lifted the title says what, for example `Tree · moving pane zsh`.

A pane line carries the mark of its own notification (`▲`, `◆`, `■` or `●`, section 5.8), and a window or session line carries the most urgent mark of the panes inside it, even when its branch is closed, so that you can see from the tree where something is waiting. The marks have the same colours as on the status bar.

The place you are in is marked the same way in every tier: the session, the window and the pane you are in end with ` *` after the name, as in the lists, and no tier has a `●` before a name, because `●` means only a notification of class `info` (or a command that ended well) everywhere it is drawn.

`m` opens the tree with the current pane already lifted (the choice on its window); `M` opens the tree with the current window already lifted (the choice on its session). Putting down works like this:

| Lifted | Put on | Result |
|---|---|---|
| Pane | Another pane | Splits the place of the target pane: the target stays on the left, the moved pane goes on the right |
| Pane | A window | The same as putting it on the focused pane of that window |
| Pane | A session | Becomes a new window at the end of that session |
| Window | A window | Stands right after the target window (the same session reorders, another session moves it over) |
| Window | A session | Becomes the last window of that session |

The program in the pane is not restarted and its scrollback stays; only its size changes. An invalid target (the lifted item itself, the window of that very pane, a pane inside the lifted window, a window already at the end of its session, a window with no room to split) changes nothing. A zoomed target window is unzoomed first. When the last pane leaves a window, that window closes; when the last window leaves a session, that session closes, and you follow the item that was moved. After putting down, the tree closes and focus follows the moved item. The left, right and lift keys can be rebound in `[keys.list]` (commands `list.left`, `list.right`, `list.lift`); a key that is bound no longer goes into the filter box.

## 4. Configuration file

TOML format. A misspelled key is reported with a suggestion ("did you mean ..."). Check before use with `arcade config check`: it lists every wrong key and value with its line and a suggestion. A file that is not valid TOML at all (a key written twice in one table, a missing quote) stops at that first mistake, because nothing after it can be read; fix it and check again. Reload while running: prefix, then `r`. With no file, every default is used.

| Key | Meaning | Default |
|---|---|---|
| `[keys] prefix` | The prefix key | `"ctrl+m"` |
| `[keys] direct-modifier` | The modifier of the direct layer; `"none"` turns this layer off | `"ctrl+alt"` |
| `[keys] nav` | The four movement characters, in the order left, down, up, right | `"hjkl"` |
| `[keys] hint` | `true` shows a line of key hints on the status bar half a second after the prefix and while Ctrl is held; `false` leaves the bar alone (section 3.1) | `false` |
| `[keys] repeat-window-ms` | Accepted so old files load; it does nothing (keys repeat while Ctrl is held, section 3.1) | none |
| `[keys.prefix]` (or `[keys.after-prefix]`) | Rebind the keys after the prefix | table in 3.1 |
| `[keys.direct]` | Rebind the direct layer keys (do not write the modifier, Arcade adds it) | table in 3.2 |
| `[keys.copy]` | Rebind the copy mode keys | table in 3.3 |
| `[keys.list]` | Rebind the selection list keys (a letter that is bound no longer goes into the filter box) | tables in 3.4 and 3.5 |
| `[status] position` | `"bottom"`, `"top"` or `"off"` | `"bottom"` |
| `[status] number` | Where the window number stands in a tab: `"right"` of the name, `"left"` of it, or `"off"` (the keys that use numbers still work). The number is a badge with colours of its own, apart from the name | `"right"` |
| `[status] tab-style` | How a tab is drawn: `"pill"` (round ends; needs a font with the Powerline glyphs `U+E0B4` and `U+E0B6`, and puts an icon `U+E795` before the session name) or `"flat"` (plain blocks of colour, plain characters only, no icon) | `"pill"` |
| `[status] tab-format` | What a tab says besides the number, a text with the fields `{name}`, `{title}`, `{program}` and `{directory}` (section 5.3) | `"{name}"` |
| `[status] title-format` | The title Arcade sets on the outer terminal's window, with the fields `{session}`, `{number}`, `{name}`, `{title}`, `{program}` and `{directory}`; an empty text means Arcade sets none | `"{session}:{number} {name} · {title}"` |
| `[status] running-after` | How many seconds a command (by the shell prompt marks, section 5.15) runs before its tab shows `▸`, unless its program reports its own progress (section 5.8); `0` turns it off | `2` |
| `[status] progress-expires` | How many seconds a progress report (`OSC 9;4`, section 5.8) stays when it is not repeated; `0` keeps it until the program takes it away | `30` |
| `[status] state-style` | How a tab with a state looks (section 5.8): `"dark"` (a very dark badge, symbol in its colour), `"plain"` (the symbol in its colour on the name, no badge), `"filled"` (a badge filled with the colour of the state) or `"number"` (the number stays, on the colour of the state) | `"dark"` |
| `[status.state.<state>]` | A `symbol` and/or a `color` of your own for a state. The states are `approval`, `input`, `error`, `info`, `running`, `progress`, `failed`, `finished` and `paused`. A symbol is exactly one cell wide (a two-cell or empty one is refused); a colour is written `"#rrggbb"` and is used as given, without any change for contrast. `progress` has no symbol of its own (it is the rising block that shows the value), so only its colour counts, and so for `paused`. What is left out keeps its default. A reload applies it without a restart; a wrong entry is refused with its line by `arcade config check` and by the reload | none |
| `[status] blink` | A list of state names (the same nine as `[status.state]`) whose symbol blinks on the status bar: it changes between its colour and a dimmer one, the symbol itself and the width of the bar stay as they are (section 5.8) | `["approval", "input"]` (`[]` turns blinking off) |
| `[status] state-number` | `alternate`: a tab with a state takes turns between its symbol and its number in its badge, one phase per `alternate-interval` (the number in the colour of the state, on the same dark badge); `replace`: the symbol takes the place of the number, as before, and nothing ticks | `"alternate"` |
| `[status] alternate-interval` | How long each phase of the turn lasts, in milliseconds; at least `200`, a lower number is refused | `2000` |
| `[status] blink-interval` | How long each half of a blink lasts, in milliseconds (a blink is one bright half and one dim half); at least `200`, a lower number is refused | `1000` |
| `[status] running-quiet` | How many seconds a running command may print nothing and still show `▸`: a program that waits and prints nothing (`caffeinate`, an idle ssh session or editor) is not shown as running, and `▸` comes back as soon as it prints again; `0` shows `▸` whatever it prints | `30` |
| `[status] quiet-current-tab` | The tab of the window you are in shows only a state that wants you (approval, input, error, a failure), with its number still; `false` shows every state there too, in the accent colour (section 5.8) | `true` |
| `[status] finished-after` | How many seconds a command has to run for its end to stay on the tab of a pane you are not looking at (`●` ended well, `✗` ended with an error); `0` turns it off | `10` |
| `[status] right` | A text for the right end of the status bar, with the fields `{cpu}`, `{memory}`, `{load}`, `{time}`, `{host}` and `{command:<name>}` (section 5.20). Empty means nothing is drawn, and nothing is measured | `""` |
| `[status] time-format` | The format of `{time}`, as the C function `strftime` reads it (`%H:%M`, `%a %d %b`, ...) | `"%H:%M"` |
| `[status] right-interval` | How often the figures of the right side are looked at, like `5s`; at least `1s` | `"5s"` |
| `[status.command.<name>] run` / `interval` / `timeout` | A shell command whose first line is the value of `{command:<name>}`, how often it runs and how long it may take before it is killed | `interval = "10s"`, `timeout = "5s"` |
| `[window] name-from` | Where the automatic name of a window comes from: `"directory"`, `"program"` or `"title"` (section 5.3) | `"directory"` |
| `[window] name-follow` | Whether the automatic name goes on following its source after the window was made | `false` |
| `[session] on-end` | What happens to your screen when the session you are in ends: `"switch"` moves you to another session (the one you used last, else the first in the list) and shows `session <old> ended; now in <new>` on the status bar for a few seconds; `"detach"` leaves Arcade as before. With no other session left, Arcade exits either way | `"switch"` |
| `[window] base-index` | The number of the first window | `1` |
| `[window] renumber` | Number the windows again when a window goes away | `true` |
| `[scrollback] lines` | How many lines of scrollback to keep for each pane | `50000` |
| `[scrollback] show-position` | Show `[above/history]` on the first row of a pane that is scrolled back or in copy mode (section 3.3) | `true` |
| `[scrollback] sticky-command` | Name, on the first row of a pane that is scrolled into a command's output, the command that printed it (section 3.3; needs the prompt marks of section 5.15) | `true` |
| `[mouse] copy-on-release` | Letting go of the mouse after a selection (a drag, a double or a triple click) copies it and leaves copy mode, as tmux does by default | `false` |
| `[terminal] allow-images` | Pass the images a program in a pane draws with the kitty graphics protocol (placeholder form) to the terminal Arcade runs in, so yazi can preview images (section 5.25) | `false` |
| `[clipboard] mode` | `"osc52"`, `"command"` or `"off"` | `"osc52"` |
| `[clipboard] command` | A command that receives the text on its standard input; required when `mode = "command"` | none |
| `[clipboard] allow-pane-write` | Let the program in a pane set the clipboard | `true` |
| `[links] underline` | Draw the cells of a hidden link that is passed on with a dotted underline, unless the program underlined them | `true` |
| `[links] command` | The program that opens a link with `o` in copy mode, as a list of words; the address is added as the last word | `["open"]` on macOS, `["xdg-open"]` elsewhere |
| `[upgrade] auto` | An `arcade` that attaches and finds the running daemon older than itself first asks the daemon to continue as this arcade (see 5.13); `false` only prints a hint | `true` |
| `[panes] remain-on-exit` | `true` keeps every pane when its program ends, with what it printed, until a key is typed in it or it is closed (section 5.21); `false` closes it as before | `false` |
| `[panes] display-time` | How long the numbers of `display-panes` stay on screen (section 5.22), such as `"2s"`; at least `1s` | `"2s"` |
| `[environment] update` | The variables a client that attaches hands over to the panes made after it (see 5.18). A list of names; it replaces the default | `DISPLAY`, `KRB5CCNAME`, `SSH_ASKPASS`, `SSH_AUTH_SOCK`, `SSH_AGENT_PID`, `SSH_CONNECTION`, `WINDOWID`, `XAUTHORITY` (tmux's list) and `TERM_PROGRAM` |
| `[power] prevent-sleep` | Keep the machine from sleeping on its own while idle, as long as the daemon runs | `true` |
| `[notification] auto-jump` | Go to the pane that sent a notification out when the terminal window gets the focus back; off by default (section 5.8) | `false` |
| `[notification] tab-mark` | The mark of a notification on the tab of its window (section 5.8) | `true` |
| `[notification] pane-mark` | The small mark at the top right of a pane out of focus, in a window of several panes; the border of such a pane already tells its state (section 5.8) | `false` |
| `[notification] status-count` | What the count at the right end of the status bar counts: `"other-sessions"`, `"all"` or `"off"` | `"other-sessions"` |
| `[notification] push-when-host-focused` | Send a notification out even when the terminal window has the focus, for a pane other than the one in focus | `true` |
| `[notification] osc` | The escape sequence a notification from `arcade notify` goes out as: `"777"` (title and body) or `"9"` (one message) | `"777"` |
| `[notification] expire-info-after` | Seconds after which an `info` notification nobody has looked at goes away by itself (section 5.8); a whole number, one or more; absent keeps it until it is looked at | off |
| `[notification] push-interval` | Seconds between two sends out for one pane (0 for no limit) | `5` |
| `[notification] bell-interval` | Seconds between two bells for one terminal (0 for no limit) | `2` |
| `[notification] mute-sources` | List of source names whose signals are dropped, for example `["claude-code"]` | none |
| `[notification.approval]`, `.input`, `.error`, `.info` | Four true or false keys per class: `indicator` (makes a mark), `bell` (rings the terminal), `osc` (asks the terminal for a notification of its own), `clear-on-focus` (looking at the pane takes it away) | `approval`, `input`, `error`: indicator, bell and osc on, clear-on-focus off; `info`: indicator, osc and clear-on-focus on, bell off |

How to bind a key in the `[keys.*]` tables:

```toml
[keys.prefix]
"q" = "pane.zoom"                                   # bind a command
"x" = false                                         # remove a default key
"H" = "pane.resize-left"                            # bind a shifted key
"w" = "window.select 3"                             # a command with an argument
```

How to change what the states look like (a nerd-font symbol for "running", another green for "finished"; the file is read again by the reload and `arcade config check` names a wrong entry with its line):

```toml
[status]
state-style = "dark"

[status.state.running]
symbol = "\uf04b"        # a nerd-font "play" glyph: it must be one cell wide
[status.state.finished]
color = "#8bd5ca"         # a different green, used as written
```

Binding one key twice in the same table is an error. See the command names with the prefix, then `?`.

### Example file for the author's machine

Prefix `ctrl+m`, direct layer `ctrl+alt`, movement `hnei` (left `h`, down `n`, up `e`, right `i`), status bar on top:

```toml
[keys]
prefix = "ctrl+m"
direct-modifier = "ctrl+alt"
nav = "hnei"

[status]
position = "top"
```

With `nav = "hnei"`, copy mode changes as follows: `h n e i` move left, down, up, right; search next is `k` (in place of `n`), search previous is `K` (in place of `N`), end of word is `j` (in place of `e`). Selection lists use no letters for movement (see 3.4).

## 5. Good to know

A word used below: an **OSC sequence** is a short message, invisible on the screen, that a program writes to the terminal to ask for something other than text, and that a terminal passes on in the same way. The number says what is asked: OSC 8 marks text as a link, OSC 52 sets the clipboard, OSC 133 marks where a shell prompt and a command's output begin, OSC 9 and OSC 777 ask for a desktop notification.

**5.1 Lock.** The prefix then `g` (or `Ctrl+Alt+g`) puts Arcade in the locked state: every key goes straight to the program in the pane, the prefix included, and the status bar says `LOCK`. Only `Ctrl+Alt+g` unlocks: the prefix then `g` does not, because the prefix is passed to the program while locked. Use it when running Arcade inside Arcade or inside tmux. The key that unlocks is the one bound to `arcade.lock` in the direct layer (`[keys.direct]`); when that layer is off or has no such key, Arcade refuses to lock and says `no key would unlock`. Before you lock for the first time, check that your terminal sends the key: `arcade keys test` shows what Arcade receives when you press it. A terminal with old key codes sends `Ctrl+Alt+g` too; inside tmux it depends on tmux passing it on, so try it there before you rely on it.

**5.2 The `Ctrl+m` prefix needs the newer keyboard protocol.** On an old-style terminal, `Ctrl+m` is identical to the Enter key, so Arcade can tell them apart only when the outer terminal supports the kitty keyboard protocol (Ghostty does). When Arcade runs inside tmux, `Ctrl+m` cannot be used, because tmux does not pass this protocol to the program inside. To use another prefix, set `prefix = "ctrl+b"` (or any key you like) in `[keys]`.

**5.3 Window names and the window title.**
- **Window names.** A window made now is called after the last part of the directory its first pane started in (`arcade`; `~` for your home directory), and the name then stays, whatever the shell does. Two windows made in the same directory therefore have the same name: their numbers tell them apart, and the prefix then `,` gives one a name of your own. `[window] name-from` changes the source: `"program"` is the program in the foreground of the focused pane (`zsh`, `nvim`), `"title"` is the title that program set (OSC 0 or 2; the directory until it sets one). With `[window] name-follow = true` the name goes on following its source (looked at about once a second, while the screen is drawn anyway). The prefix then `,` gives a window a name of your own, which then stays; renaming it to an empty name gives it back to the rule above at once. A session is first called after the directory it started in (with `-2`, `-3` added when that name is taken); the prefix then `$` renames it.
- **Where a new window starts.** A window made by a key, by `arcade run window.new` or by pane break starts its shell in the directory the shell of the pane in focus is in now, and is named after the directory its own shell starts in (with `name-follow` off the name then stays). `arcade run window.new <directory>` starts the shell in that directory instead (a directory that does not exist is ignored). `arcade upgrade --restart` uses this, so each remade window is named after its own directory.
- **What a tab says.** A tab is the text of `[status] tab-format`, by default just the window's name, and the window number as a badge. `[status] number` puts the badge right of the name (default), left of it, or hides it. `[status] tab-style` draws a tab with round ends (`pill`, the default) or as plain blocks (`flat`); both use the same layout and colours, so a tab is as wide in one as in the other apart from the two end cells of a pill. What the window's panes say (a notification, a progress report, a command) shows in the badge, where the symbol and the number take turns (one phase each, `[status] alternate-interval`), so a tab does not change width when a mark comes or goes (see 5.8, "The status of a tab"); with `number = "off"` there is no badge, and one cell after the name is kept for it. The colours are the Catppuccin Frappe ones, written as red, green and blue, so they do not follow the 16 colours of your terminal's theme; the current tab is a block of the accent colour (mauve) with dark text, and its number is mauve on a dark badge. The format may use `{name}`, `{title}` (what the program in the focused pane set, cut to 24 cells with a `…`, drawn in a quieter colour than the name), `{program}` and `{directory}`; for example `"{name} {title}"` shows both. The tree and the window list show the same text after the number. A format with a field that does not exist is a mistake that `arcade config check` and the reload report, and the default is used. A program that changes its title often (a spinner) only makes the status bar draw again, not the panes.
- **A picture of the bar.** The same three windows (the second is the current one and zoomed, the third has a notification, shown in its badge in the symbol phase; in the number phase the badge shows its number) in each style, with `number = "right"`:

  ```
  pill:   (  work ) ( sh  1 ) ( vim [Z]  2 ) ( logs  ◆ )
  flat:    work     sh  1    vim [Z]  2    logs  ◆
  number phase: (  work ) ( sh  1 ) ( vim [Z]  2 ) ( logs  3 )
  ```

  In the pill style the round ends are drawn with `U+E0B6` and `U+E0B4`, and the session name has a green icon block before it. In the flat style nothing outside the ordinary character set is used. One cell of the bar's own colour stands between two tabs. A click anywhere on a tab, ends included, selects its window. The text of a tab (with the zoom mark) is in the name's block, and a notification or a report takes the place of the number in the badge, so the tabs to the right do not move when one appears. The symbol is in its own colour on the badge's background, in both styles, so the tab stays one shape.
- **How a format fills in.** `{{` and `}}` write a brace. A field that is empty is left out together with the text just before it (the text that joins it to what comes before), so no separator is left hanging: `{session}:{number} {name} · {title}` with no title is `work:1 sh`. The text before the first field that shows is left out too, unless it starts the format, and the text after the last field stays only while that field shows. A `{title}` equal to the `{name}` counts as empty, so nothing is said twice.
- **The title of the outer terminal** is made from `[status] title-format`: by default `<session>:<number> <name> · <title>`, the Arcade part first and the program's own title (the focused pane's, OSC 0 or 2) after it, so the window of your terminal says which session and window it shows and what runs in it. Leave `{title}` out of the format to keep the program's title off the window; an empty format (`title-format = ""`) means Arcade sets no title on your terminal at all. A title is cut to 200 characters and loses control characters. It is sent when it changes and only then.
- **A title lasts as long as its program.** When the program that set a title has ended, the title goes and the window's name shows again (a title set by the shell itself stays). A program that saves the title before it changes it (`CSI 22 t`) and restores it when it ends (`CSI 23 t`) works as in other terminals: up to 10 titles are kept for each pane, and the icon-only forms (`22;1`, `23;1`) change nothing. One limit: a program that sets a title and ends faster than Arcade can read what it wrote looks like the shell's own, and its title stays.

**5.4 Clipboard.** By default `y` in copy mode sends the text to the outer terminal with OSC 52, so the outer terminal must allow it. The `command` mode pushes the text into a command you choose, for example:

```toml
[clipboard]
mode = "command"
command = "pbcopy"
```

A program in a pane can also set the clipboard with OSC 52 when `allow-pane-write = true`; set it to `false` to block that. Reading the clipboard from a pane is always refused. Each copy shows a notice on the status bar that goes away by itself after 3 seconds. The internal buffer keeps the latest copy; the prefix then `]` pastes it.

**5.5 Using it next to tmux.** The two programs are independent, each with its own daemon and socket. Arcade does not touch tmux.

**5.6 Keeping the machine awake.** As long as the daemon runs, Arcade keeps the machine from sleeping on its own while idle (on macOS with a `caffeinate` process that is a child of the daemon, on Linux with `systemd-inhibit` if present). The display still turns off by the machine's settings, and closing the lid or pressing Sleep still puts the machine to sleep. On battery, leaving the daemon alive overnight drains the battery faster; to turn this off, set `prevent-sleep = false` in `[power]` and reload the configuration.

**5.7 Mouse.** Arcade turns on mouse reporting in the outer terminal when you enter a session and turns it off when you leave.
- Click on a pane to move focus there. A left press on a divider (a line between two panes) and a drag move that divider: the two sides it separates are resized as the resize keys do (the same smallest sizes; a pointer that goes further stops the divider at the limit), the divider ends under the pointer, and the programs in the panes are told their new sizes at the screen update rate, not once for each mouse move. In nested splits the divider under the pointer moves, not another one. A cell where one divider ends on another belongs to the one it ends on. The button coming up, anywhere on the screen, ends the drag. A press on a divider that is not followed by a drag does nothing. Arcade takes this even when a program beside the divider turned on mouse reporting (a divider is not part of a pane): nothing is sent to a pane and no selection starts. A zoomed pane has no dividers. Clicking on a divider does nothing else. A left click on a window's tab on the status bar shows that window, as the prefix and its number does (the previous-window key then comes back to the one you left); a click on the session name, on the blank between tabs, on the words at the right end, or with another button, does nothing (a click on a marker `‹` or `›` that stands for hidden tabs selects the nearest hidden window on its side, section 5.8), and neither the click nor a drag that starts on the bar reaches a program in a pane. This works with the bar at the top or at the bottom, also while a program has turned on the mouse. While a prompt, a message or the key hint takes the place of the bar, and while the tree or a list is open, a click on that row does nothing.
- Scrolling up over a pane enters copy mode and scrolls 3 lines per notch; scrolling down to the bottom leaves copy mode by itself (only when the scroll opened that copy mode; a copy mode opened with a key stays). Scrolling acts on the pane under the pointer, which does not need focus.
- Dragging in a pane enters copy mode and selects text from where you pressed to where you let go. Letting go only keeps the selection and does not copy: press the copy key (`y`) to copy, or the leave key to drop it (with `[mouse] copy-on-release = true` letting go copies and leaves copy mode, as tmux does). A double click (two left presses within 300 ms on the same cell) selects the word under the pointer: a run of letters and digits (with `_`), or a run of punctuation, or a run of spaces, not going over the end of a line; a triple click selects the whole line (a line the terminal broke over rows counts as one). Keeping the button down after the second or the third press and dragging then grows the selection by whole words or by whole lines, in either direction. Only the left button does this, and only where Arcade has the mouse; the press after a third one starts a fresh first click. The state word on the bar says `VISUAL` after a double click and `V-LINE` after a triple click. The selection does not spill into a neighbouring pane. While the button is held, a pointer on the first row of the pane or above it scrolls the view up into the history by itself (one row every 50 ms, up to 5 rows at a time the further the pointer is outside), and the selection grows with it; on the last row or below it the view scrolls down to the live bottom. It goes on while the pointer stands still, and stops when the pointer comes back inside, on release, at the top of the history and at the bottom. The pointer may go over another pane, a divider or the status bar: the drag stays in the pane it began in, and the columns stay inside it. `[above/history]` follows the scroll.
- A program in a pane that has turned on mouse reporting (Neovim, btop, lazygit) gets the mouse actions directly, with coordinates counted inside the pane, and Arcade does not select text or scroll in its place. To have Arcade handle it anyway, hold **Alt** while clicking, dragging or scrolling. **Shift** does the same when the outer terminal passes it on, but most terminals keep Shift+mouse for their own selection (next point) and Arcade never sees it. The border between two panes is never part of a pane: a press, a wheel turn or a move on it is not sent to any program.
- The outer terminal has a selection of its own, usually used by holding Shift while dragging. That selection does not know pane boundaries and is outside Arcade's reach, so it can sweep across both panes.
- A program that asks for the old xterm mouse reporting forms 1005 or 1015 is recognised. A program that asks for all motion without a button (mode 1003) only receives motion while a button is held.

**5.8 Notifications.** A program in a pane can ask for your attention with a bell (BEL), with `ESC ] 9 ; <message> ST` (OSC 9) or with `ESC ] 777 ; notify ; <title> ; <body> ST` (OSC 777). Each of these makes a notification of the class `info` for that pane, with the source `terminal`. A progress report (`ESC ] 9 ; 4 ; ...`) is not a notification (see the next paragraph), and the kitty notification protocol (OSC 99) is swallowed without making one.

**Progress reports.** A program can show a progress bar in the window of your terminal with `ESC ] 9 ; 4 ; <state> ; <value> ST` (state 0 removes it, 1 is a value from 0 to 100, 2 an error, 3 an unknown amount, 4 paused). Arcade passes the report of the focused pane of the window you are looking at on to your terminal, so a terminal that draws it (Ghostty shows a bar under the title) does so as it does without Arcade. When you move to another pane or window, the bar of the pane you moved to is shown if it has one, and otherwise the bar is removed; when the program ends, and when you detach, the bar is removed. A report that arrives again with the same state and value is passed on again, because programs repeat it to keep the bar. A report with a state or value out of range is ignored. A report does not stay for ever: when no new report arrives for `[status] progress-expires` seconds (default 30; `0` keeps it until the program takes it away), Arcade takes it away itself, from the tab and from your terminal's bar, so a program that was ended or killed without saying so does not leave a mark behind. Arcade could not find out how often real programs repeat their report (a coding agent reports only while it works, and no tool documents an interval), so the value is a guess: a program that reports once and stays silent for longer than this loses its mark; raise the value or set `0` if that happens (Ghostty also drops a bar by itself after about 15 seconds). Separately, a report goes at once when the program that made it is no longer in the foreground of the pane (it ended and the shell is back, or its process group is gone), without waiting for the time. In a pane whose shell sends the prompt marks (5.15), a new prompt or the end of a command also takes that pane's report away at once. Moving a window to another session, a screen change (the alternate screen) and `arcade upgrade` do not clear it and do not copy it.

**The status of a tab.** What the window's panes say shows on the tab in its badge, where the number stands: the symbol and the number take turns there, one phase each (`[status] alternate-interval`, default one second), in the same width (a two-digit number keeps two cells), so a tab is as wide with a state as without and the tabs to its right never move. A tab with nothing to say shows its number as always. By default (`[status] state-style = "dark"`) the symbol stands in a very dark badge (darker than the bar and than the tab's name block) where the number stood, in the bright colour of its state, bold, never darker than that colour (each colour reads at a contrast of 4.5): red for a notification that asks for approval (`▲`), yellow for one that asks for input (`◆`), pink for an error (`■`), teal for information (`●`), red for a failed report or command (`✗`), blue for a progress level and for something that runs, green for something that finished well, a quieter grey for a paused report. A badge that shows a symbol is still the window with its number by its place: tabs stay in number order, and the tree, the window list and the notification list keep the numbers, so prefix and the digit still jumps to it. With `[status] number = "off"` there is no badge, and the one cell reserved after the name shows the symbol instead. The same shapes and colours are used in the pill and the flat style. Four looks are available with `[status] state-style`:

| Value | What a tab with a state looks like |
|---|---|
| `"dark"` (default) | a very dark badge (darker than the bar) with the symbol in its bright colour |
| `"plain"` | no badge: the symbol in its bright colour on the name block, where the number stood |
| `"filled"` | a badge filled with the colour of the state and the symbol in the bar's dark text colour |
| `"number"` | the badge keeps its number, its background takes the colour of the state and the number is in the dark text colour; no symbol is drawn on the tab |

**The current tab.** The tab of the window you are in is the only block of the accent colour (Catppuccin Frappe mauve) on the bar, with dark bold text, so it is found at a glance among the grey tabs; the part of the tab that comes from `{title}` is dark too, not bold, so the name still stands out, and its number is mauve on the dark badge beside it. With `[status] quiet-current-tab` (on by default) that tab shows only a state that wants you: approval, input, error, a failed report or command, in their own colours. Running, a level, paused, finished and a notification of class info are not drawn there: you are looking at that window already (one exception: a long command that ended well in a pane that a zoomed pane hides still shows `●`, since that pane cannot be seen), and its badge keeps its number still instead of taking turns with a symbol while the other tabs do (the pane's own corner mark and your terminal's progress bar still say it). With `quiet-current-tab = false` every state shows on the current tab too, and one that asks nothing of you has its symbol in mauve instead of its own colour; a colour you set in `[status.state.<state>]` wins everywhere. In the plain look the state of that tab is drawn on the dark badge, as in the dark look, because the name block cannot carry a symbol.

**Blinking.** By default the states that wait for you, `approval` and `input`, blink; `[status] blink` takes a list of any of the state names instead, and `[status] blink = []` turns blinking off. The symbol of those states alternates between its colour and a dimmer one every `[status] blink-interval` milliseconds (default 1000, one second), so a tab that waits for you is easy to see. It changes the colour of the same symbol only; nothing moves. It blinks where the status bar draws the symbol: on the tab, on the `‹` and `›` markers that stand for hidden tabs, and in the counter for the other sessions. The mark in the corner of a pane, the tree and the lists do not blink, because they are not drawn again at each step. All blinking symbols change together, and a blink goes on while your terminal window is not the one in front. A tick draws again only the cells that changed (about a hundred bytes), and Arcade wakes up for a blink only while a symbol that blinks is on the bar of an attached client: with nothing blinking there is no timer at all. `arcade config check` and the reload name a state or a number that does not fit.

A quiet tab keeps its grey badge with the number whatever the look, and the current tab keeps its accent badge when quiet. The look and the symbols and colours below can be changed per state with the table `[status.state]` (the settings table in section 4 has the details); the same symbol and colour are used everywhere the state is drawn: on the tab, in the counter, in the corner mark of a pane, in the tree and in the notification list.

| Symbol | Meaning | Rank |
|---|---|---|
| `▲` `◆` `■` | a notification of class `approval`, `input` or `error` (section 5.8) | 1 |
| `✗` (red) | a progress report that failed | 2 |
| `✗` (red) | a long command that ended with an error while you were not looking (needs the prompt marks, 5.15) | 3 |
| `▁` to `█` (blue) | a progress report with a value: the block rises with it, `▁` for 0 to 12 up to `█` for 88 to 100; the same block in a dimmer colour when the report is paused | 4 |
| `▸` (blue) | something is running: a progress report with no amount (state 3, what a coding agent reports while it works) or a command that has run for `[status] running-after` seconds and printed something in the last `[status] running-quiet` seconds (needs the prompt marks, 5.15, and after `arcade upgrade` only a command that starts later: 5.13); one symbol for both. A command whose program makes a progress report of its own (a coding agent does) is not shown as running any more from that report on: the program says itself when it works, so an agent that waits for you leaves its tab quiet. The tree tells them apart in words: `(working)` and `(running 1m20s)` | 5 |
| `●` | a notification of class `info` (something finished), or a long command that ended well while you were not looking (green) | 6 |
| the number | nothing | |

So a coding agent that reports "working" shows `▸`, and one that asks for you shows the mark of its notification (`◆` or `▲`) instead. The report of the focused pane is shown; when that pane has none, the report of another pane of the window is. The number is back when the report is removed or the notification is cleared. The two command states are cell states only: they ring no bell, send nothing to the desktop and are not in the list of notifications; the end of a command is taken away when you look at the pane or type into it, as a notification of class `info` is, and a command that is short, or that ends while you watch, leaves nothing. The tree says the same in words after the name (`(running 1m20s)`, `(finished well)`, `(finished with an error)`). The exact number is not on the tab: the tree shows it in words after the name of the window and of the pane (`(42%)`, `(error 30%)`, `(paused 55%)`, `(working)`). When tabs are hidden by a narrow bar, the marker of the hidden tabs carries the most urgent `▲` `◆` `■` `✗` `●` among them. The end of a long command (`●` ended well, `✗` ended with an error) is dropped the moment you look at its pane (it becomes the focused pane of the window shown while the terminal window has the focus, or the terminal window gets the focus back), and it is not raised at all for a command that ends in a pane you are looking at.
- A pane has at most one notification. Four classes, most urgent first, each with a mark of one cell and a colour: `▲` approval, `◆` input, `■` error, `●` info. The mark is the same one cell wherever it is drawn, and a window shows its most urgent mark. A program in a pane can only make `info`; the other three come from `arcade notify` (see 5.9). Each place can be turned off:
  - **The tab** of the window wears the mark in its badge, in place of the number (`tab-mark`).
  - **The pane** is told by its border: the lines next to a pane that is shown but not in focus take the colour of its state while it holds a notification of any class or the end of a command (drawn like the edges of the pane in focus, described near the start of this guide). With `pane-mark = true` it also wears the mark in the top right cell, only when it is out of focus, the window has several panes and the pane is at least 12 columns wide (`pane-mark`). It covers that one cell of what the program drew; with one pane the tab already says it, and the pane you are in needs no mark.
  - **The count** at the right end of the status bar counts what the tabs cannot show, the panes of the other sessions, as one piece in the style of the bar (`●2`), and draws nothing when there are none (`status-count`: `"other-sessions"`, the default, `"all"` counts every pane that has a notification, `"off"` draws nothing). It counts panes, not signals. It says where the notifications are: with one other session holding some it reads `<session name> ●1` (the name cut in the middle with `…` to at most 12 cells); with several it names the session holding the most urgent one, then `+N` for the other sessions, then the symbols and counts (`hahaa +1 ▲1  ●2`). It is the first thing to give way on a narrow bar: the name goes first (before any tab is cut), then the whole counter, before the current tab is touched. A left click on the counter opens the list of notifications (the key `a` after the prefix) with the most urgent notification of the other sessions chosen; Enter there goes to that pane, switching to its session. The list says where each notification is first (session, window, pane), so a row of another session is told from one of this session; `arcade notify list` prints the same outside Arcade (section 5.9). While another session holds a notification, the key hint after the prefix keeps the hint of the list of notifications (`notes`) first, so a narrow hint line still shows it. Nothing is added to what the count counts, and a notification of a session nobody has attached stays until its pane is looked at, typed into, or cleared (`arcade notify clear`, or Delete in the list).
- An `info` notification goes away as soon as you go to the pane, and is not kept at all for the pane you are in. A pane that is shown but not in focus keeps its `info` (and the mark of a command that ended) for 3 seconds of looking at the window, with its border in the colour of the state, and then it goes: while a client is attached and its terminal window has the focus, every pane drawn on the screen is glanced at (in a zoomed window only the zoomed pane is drawn, so the hidden panes keep theirs). If the terminal window loses the focus, or you leave the window, before the 3 seconds are over, the notification stays and the next glance starts its 3 seconds again; a new `info` for a pane you are glancing at starts its own 3 seconds. The 3 seconds are fixed, not a setting. The classes `input`, `approval` and `error` keep the coloured border until you go to the pane (when its class clears on focus) or type into it. The mark that a long command leaves on a tab follows the same rule. When the terminal window does not have the focus nothing is cleared. A notification of another class stays until you type into the pane.
- `[notification] expire-info-after = <seconds>` lets an `info` notification that nobody has looked at go away by itself after that many seconds, as if its pane had been looked at: its mark leaves the tab, the pane, the tree and the counter, `arcade notify list` no longer shows it and `Ctrl+Alt` + `a` no longer goes to it. It is off when absent (the default), and the value is a whole number of seconds, one or more. The classes `input`, `approval` and `error` never expire. The mark that a long command leaves on a tab (`finished`) is not a notification, so this setting does not touch it.
- A notification goes away with its pane, and stays when you detach and attach again.
- A pane that sends more than 20 signals in a second keeps only the last of the excess.
- **Going to a pane that needs you.** `Ctrl+Alt+a` goes to the pane whose notification is the most urgent; among the same class, the pane that has waited longest comes first. The pane you are in is skipped, so pressing the key again goes to the next one; across sessions, the client changes session. When nothing waits, or only the pane you are in has a notification, a message says so.
- **The list.** The prefix then `a` opens a list of the notifications, most urgent first, each line with the class, the source, the title and message, how long it has waited and where the pane is (as `work › 1 arcade › zsh in arcade`). Type to filter, Up and Down (or `Ctrl+p` and `Ctrl+n`) to move, `Enter` to go to the pane, `Delete` to clear the chosen notification (the list closes when none is left), `Esc` to close.
- **Clearing by hand.** The prefix then `q` clears the notification of the pane you are in; the prefix then `A` clears all of them. The command names are `notification.next`, `notification.list`, `notification.clear` and `notification.clear-all`; `arcade run notification.list` prints the notifications as lines of tab-separated fields (class, source, pane, seconds waited, place, title, message).
- **Out to the terminal you run Arcade in.** When a notification takes effect for a pane that you are not looking at, Arcade asks the terminal (Ghostty, iTerm2 and others) to get your attention: a notification of its own (the escape sequence OSC 777, or OSC 9 for a message that came without a title), and, for the classes `approval`, `input` and `error`, a bell. Whether a sound or a system notification shows is the terminal's decision. Arcade builds a new sequence from the cleaned title and message; it never passes on what the pane wrote. A signal from `arcade notify` goes out as OSC 777 with the title, or the source when there is no title, and the message as body; a bare bell from a program makes the indicator only.
- **When Arcade thinks you are looking.** Arcade turns on the focus reporting of the terminal (mode 1004) and learns when the terminal window gets or loses the focus. You are looking at a pane when it has the focus in Arcade and the terminal window has the focus. Nothing goes out for that pane, and an `info` notification for it is not kept. When the terminal window has lost the focus, even the pane in focus counts as not looked at: its notification is kept and sent out, and an `info` one goes away when the window gets the focus back. A terminal that does not report focus is taken as always focused after you attach, so notifications for the pane in focus stay quiet there.
- **Going back to the pane that called.** Off by default. With `auto-jump = true` in `[notification]`, when a notification was sent out while the terminal window did not have the focus, Arcade goes to the pane of the newest one that still stands the next time the window gets the focus (the status bar shows nothing for this; the screen simply changes). Arcade cannot tell a click on the system notification from coming back to the window for another reason, so `Ctrl+Alt+o` (the key that goes back to the previous pane) returns to the pane you were in, as long as you have not moved since. With the default settings the window and the pane do not change when the terminal gets the focus back.
- **Settings.** Which classes make a mark, ring, ask for a notification or go away when looked at, the two intervals, the muted sources and the jump are in the `[notification]` tables (section 4).
- **Limits.** A pane sends out at most once in 5 seconds (a signal that comes sooner is still shown as an indicator). A terminal is rung at most once in 2 seconds; bells that come sooner wait and ring once together when the 2 seconds end.
- A pane whose size changes (a divider drag, a resize key, a split, a change of the window's size) shows its live screen again: copy mode and scrolling end in it, because the rows they count from change with the width. Panes that keep their size keep their scroll.
- **The counters and the corner mark.** The count of notifications at the right end of the bar is one piece in the style of the bar (a pill, or a block in the flat style) on the grey of a tab's name: for each class its symbol in the colour of the class, then the count in the bar's text colour, the most urgent class first (`▲2  ■1  ●3`). The mark that a pane out of focus wears in its top right corner is the same symbol in the same colour on that same grey, one cell. Neither is ever a solid block of the class colour, and every place that shows a class (tab, counter, corner, tree, notification list) uses the same symbol and colour for it.
- **A bar that is too narrow for its tabs.** The counters and the `PREFIX`, `LOCK` and `COPY` words at the right keep their place; the tabs make room in this order. First the longest names are cut short, a cell at a time, with the `…` in the middle (`everfit-microservices` becomes `everf…vices`): about half of the cells kept come from the start and half from the end, because the names of one project often begin alike and differ at the end. A name is never cut to less than seven cells (three, the `…`, three), and a name of seven cells or fewer is never cut, so `arcade` and `foundry` stay whole; when names at that size still do not fit, tabs are hidden instead. Once the hidden tabs are chosen, the room that is left goes back to the names that show, the longest first, so no name is cut more than the width requires. Every tab keeps its number and its marks, and the name of the window you are in is the last to be cut. Only when that is still not enough are tabs hidden, and the tab of the window you are in always shows. A marker stands at the end where tabs are hidden: `‹2` at the left for two tabs hidden before the first one that shows, `›1` at the right for one hidden after the last. When a hidden tab holds a notification, the marker also carries the most urgent mark among the hidden tabs on its side, in the mark's colour (`‹2▲`), so a pane that needs you is never out of sight. A click on a marker selects the nearest hidden window on its side. The session name is dropped only when the tab of your window and the markers do not fit beside it. For example, four windows with a notification on the last one, in the pill style:

  ```
  150 columns:     work   everfit-microservices    1   everfit-api    2   arcade    3   foundry ◆  4 
   80 columns:     work   ever…ces    1   ever…api    2   arcade    3   foundry ◆  4 
   50 columns:     work  ‹2  arcade    3   foundry ◆  4 
  ```
- When a pane already has a notification, a new one from the same source replaces it; one from another source replaces it only when its class is at least as urgent, and is dropped otherwise.
- Good to know: an `ESC ] 777 ; notify ; ; <body> ST` with an empty title counts as a message without a title (the same as OSC 9).
- Good to know: when the terminal window does not have the focus, the pane in focus keeps its notification and sends it out like any other pane (the usual case is an agent finishing while you are in another application); the notification of class `info` goes away when the window gets the focus back.
- Good to know: a terminal that does not report focus is taken as always focused after you attach, so it never sends out a notification for the pane in focus, and `info` for that pane is not kept.
- Good to know: the place column of the list of notifications reads like the tree path when filtered: session, window number and name, pane.

**5.9 `arcade notify`.** For hooks and scripts of other programs: it tells Arcade that a pane needs you.
- `arcade notify [--class info|input|approval|error] [--title <text>] [--message <text>] [--target <pane>] [--source <name>] [--strict]`. The class is `info` when not given. The pane is the one named by `--target`, or else the one the command runs in (the `ARCADE_PANE` variable that every pane has).
- `arcade notify clear [--target <pane> | --all]` takes one notification, or all of them, away.
- `arcade notify list [--json]` prints the notifications that wait, the most urgent first, one per line with tab-separated fields: session, window number and name, pane number (the number that `--target` takes, the one in the `ARCADE_PANE` variable of that pane) and name, class, source, the seconds waited and the message (`title: message` when both are given). With `--json` it prints one list of objects (`session`, `window`, `window_name`, `pane`, `pane_label`, `class`, `source`, `waited_seconds`, `title`, `message`). It prints nothing and exits 0 when nothing waits, and it only reads.
- `arcade notify check [--target <pane>]` is for you to run by hand: it says which pane and which socket would be used and where the pane came from, tells whether the daemon answers, sends a test `info` notification, and exits with a non-zero code when any step fails.
- `arcade notify log` lists what became of the last 100 signals (how long ago, from where, class, source, pane, and what happened). It keeps no title and no message.
- It is made not to disturb the program that calls it: it waits at most 200 milliseconds, never retries, never starts a daemon, never prints, and exits with 0 whatever goes wrong. With `--strict` it prints the reason on the error output and exits with 1. Control characters in the title and message are removed, and the title, message and source are cut to 64, 256 and 32 characters.

**5.10 Example: telling Arcade when Claude Code needs you.** Arcade has no code of its own for any coding agent; this is only an example of the two ways to use what is above.
- *Nothing to set up.* Set the notification channel of Claude Code to a kind that writes an OSC escape sequence (for example the `ghostty` kind, which writes OSC 777). Arcade reads it from the pane, shows an `info` mark, and sends a notification out to your terminal as in 5.8.
- *With classes.* Add hooks to the Claude Code settings that call `arcade notify`. The names of the hooks and the values of `notification_type` change from one Claude Code version to the next, so check them against its current hooks documentation (these were seen on version 2.1.314, except the last one, which was not tried):

| Hook | Command |
|---|---|
| `Notification` with `notification_type` `permission_prompt` | `arcade notify --class approval --source claude-code` |
| `Notification` with `notification_type` `agent_needs_input`, `elicitation_dialog` or `elicitation_url_dialog` | `arcade notify --class input --source claude-code` |
| `Stop` | `arcade notify --class info --source claude-code` |
| `StopFailure` | `arcade notify --class error --source claude-code` |
| `UserPromptSubmit` | `arcade notify clear` |

If you use both ways, the notification from the hook replaces the one from the escape sequence that comes at the same time (same source or a class at least as urgent wins, see 5.8). To tell "finished a reply" from "finished the whole task", give the hooks different `--title` values; Arcade only knows the four classes. Keep prompts, commands and transcripts out of `--message`: Arcade keeps the class, title, message, source and time of each notification in memory until it is cleared.
- Run `arcade notify check` inside a pane to see which pane and socket a hook would use, and `arcade notify log` to see what became of the latest signals.

**5.11 Keys that cannot work, and what Arcade receives.** A terminal without the kitty keyboard protocol sends old key codes, and some keys cannot be told apart in them: `Ctrl` with a digit or a symbol, `Ctrl+m` and Enter, `Ctrl+i` and Tab, `Ctrl+Shift` and `Ctrl` with a letter, and anything with Cmd. Arcade asks the terminal when you attach. If it has only old key codes and a binding of your tables needs one of these keys, the status bar shows one line, for example `3 key bindings cannot work here (first: ctrl+m); run arcade keys list`, and again each time you reload the configuration. `arcade config check` and `arcade keys list` name every such binding with the reason, for example `warning: [keys.direct] ctrl+alt+1: the terminal does not send Ctrl with a digit`; run in a terminal they ask it themselves, and `--host legacy` or `--host kitty` says what to assume when there is no terminal to ask (without either, they say the host is not known and do not guess). Two more warnings do not depend on the terminal: a `direct` binding on the prefix key is never reached, and a `prefix` binding on the prefix key stops "prefix twice" from sending it to the program; on macOS, `Ctrl+Space` never reaches the terminal. The warnings never stop Arcade from starting.

What to do about such a key: use a terminal that has the protocol, or give the command another key. In the list of keys (prefix, then `?`) a key the terminal cannot send carries a `!`. For example, `Ctrl+Alt+,` and `Ctrl+Alt+.` (previous and next window) cannot be sent by an old-style terminal; the prefix keys `y` and `u` do the same, or you bind letters instead:

```
[keys.direct]
"p" = "window.previous"
"n" = "window.next"
```

The direct layer adds its modifier, so these are `Ctrl+Alt+p` and `Ctrl+Alt+n`. Run `arcade config check` afterwards: it says whether the new keys can work.

To see what really arrives, run `arcade keys test` in the terminal you use. A key that shows nothing was taken by the system, the window manager or the terminal before it reached Arcade (for example `Alt+h` under AeroSpace), while `Ctrl+Alt+h` shows its name and the command it runs.

**5.12 Ending the session you are in.** Closing its last pane, `session.close` and `arcade kill-session` on it all follow `[session] on-end` (section 4). Sessions that already have a client of their own are not taken over; the move goes to a session nobody is looking at. Notifications of the ended session are dropped from the counter.

**5.13 Upgrading without ending sessions.** After you install a new `arcade`, just detach and attach: an `arcade` that attaches (plain `arcade`, `attach` or `new`) and finds the running daemon older than itself asks it to continue as this program first, prints one line (`arcade: upgraded 0.1.5 to 0.1.6, sessions kept`, or why it could not) and attaches. It never goes the other way: an older arcade does not replace a newer daemon. A program that the daemon could not take over is not offered again until that program changes. `[upgrade] auto = false` turns this off (a one-line hint is printed instead). You can also type `arcade upgrade` yourself. The daemon writes down everything it holds (sessions, windows, layouts, the screen and history of every pane, titles, notifications), checks that the new program can read it, and then replaces its own program in the same process. The programs in your panes keep running, because their process and terminal are never closed. Every attached screen is told to start the new program and attach to the same session, by itself, in the same terminal; you type nothing. It prints both versions, for example `upgraded 0.1.4 -> 0.1.5: kept 3 sessions, 5 windows, 8 panes`.

- Before the rehearsal the daemon runs the new program once with `--version`, with no time limit, while it goes on serving as usual: a system that scans a program it has not seen can take minutes, and nothing waits for it meanwhile. Only then does the upgrade stop the loop and rehearse, with a time limit.
- If the new program fails at any point before it says it is ready (an error, a crash, or taking too long), the old program starts again from the same snapshot, keeps everything, and `arcade upgrade` says `the upgrade was undone: <why>`. The old program is kept as a private copy next to the socket until the new one is ready, so an install that replaced or removed the file cannot get in the way.
- A command that was already running when the upgrade happened is not shown as running (`▸`) until the shell sends its next prompt mark: the daemon does not carry what the marks said across the upgrade. A report from a program (section 5.8) and the notifications are carried over.
- `arcade upgrade` changes nothing and says why when the new program is the build the daemon already runs: the same file, the same version and the same bytes (use `--force` to do it anyway). A newer build installed over the same path with the same version number (as `scripts/install-local.sh` does between releases) is a different build, so it is upgraded to without `--force`, and the result says `(different build)`. A daemon from before this check cannot say which build it runs; for it the file counts as another build when it was written after the daemon started, and otherwise the old answer stands. It also changes nothing when the file is not a regular program of yours or of the system, can be written by other users, or cannot read the snapshot. A newer snapshot is refused by an older program, so going back to an older `arcade` is not supported: use `arcade kill-server` for that.
- A daemon older than this feature (0.1.3 and 0.1.4) cannot do it, and it can tell a client almost nothing: only each session's name and its number of windows and panes. `arcade upgrade` then lists what it can see (the sessions, and the directory and foreground program of each pane as the system shows them) and what would end, and asks you to type `yes` (or takes `--restart`). It then stops the old daemon, starts the new one and makes each session again by name with the same number of windows, each with a shell; with exactly one session the shells go to the directories of the old panes in the order they were made, and directories not used are printed. Not kept: the programs running in the panes, history and screen text, split layout and sizes, window names, focus. Run it in a plain terminal window, not inside an Arcade pane (it refuses there, since the restart would end it). Attaching with a newer arcade only prints a hint naming this command, once for each program; it never restarts by itself.
- Known limits: copy mode ends (the screen is shown again as it was); cells below the text that a program cleared with a colour of their own come back with the default colour; copy mode finds prompt marks only from after the upgrade (marks in the history before it are not kept); a screen on a client of an older version that does not know the message prints `bad message from the server` and you attach again by hand.
- Restoring sessions after a reboot or a crash is not built; this only keeps them across a replacement of the program.

**5.14 What a pane is sent, and the key capture.** A pane is sent only what a key means: text as UTF-8, the codes of the keys, and the escape sequences the host sends for keys, mouse and paste. Bytes from the host that are no key are dropped: a byte that is not valid UTF-8, a control character of the range `U+0080` to `U+009F`, an escape sequence cut off by such a byte, and a kitty key report with an impossible code (zero, in that range, a surrogate, or past `U+10FFFF`). A key report in the kitty form (`CSI ... u`) is passed on only to a program that asked for that form. A character whose bytes arrive in pieces (an input method may send them one at a time) is waited for, a quarter of a second at most, before it is given up. Bytes pasted without the paste markers are text and pass the same way.

The key capture is a switch for finding out what a pane is really sent, for example when a stray character shows up before your first key. It is **off** for every pane and never turns itself on. The command `pane.capture-keys` (no key is bound to it; run it from the command palette or with `arcade run pane.capture-keys` inside the pane, or bind a key in your file) turns it on for the pane you are in, and the same command turns it off. Typed outside any pane (a shell that is not in Arcade), `arcade run` has no pane of its own, so it acts on the focused pane of the window you are looking at, in the session that has a screen attached (the one used last if several do, else the one used last); the line that appears says which pane and window it chose, for example `RECORDING every key typed in pane 6 (window 2 logs), passwords too: <file>`, so check it. While it is on, the status bar shows `RECORDING KEYS` in every window that has a pane being captured, and that line names the file. The file is in the private directory of the socket (the one that holds `default.sock`), is named `capture-pane<number>-<seconds>.log`, and only you can read it (mode 600). Every line is the time in seconds since the start, `host` (bytes read from the terminal you type in, while that pane has the focus) or `pane` (bytes written to that pane's program), and the bytes in hexadecimal. **It records everything you type in that pane, passwords included**: use it only for the minute you need, then turn it off and delete the file. It also ends when the pane closes or when the daemon is upgraded or stopped; the file stays until you delete it.

**5.15 Shell prompt marks (for copy mode's `[`, `]`, `O` and the prefix `Y`).** The keys that work on the output of a command need the shell to say where a prompt starts, where what you type starts, and where the output starts. Shells do it with the OSC 133 marks: `A` at the start of the prompt, `B` at the end of the prompt (where your typing starts), `C` when the command starts running (where its output starts) and, optionally, `D;<exit code>` when it ends. Arcade needs at least `A`, `B` and `C`: without `B` and `C` the text you type and the output cannot be told from the prompt. `D` is sent by the snippets below because other tools expect it; Arcade uses it, with `C`, for the two command states of the tab (running, and the end of a long command), which need these marks and so never show in a pane whose shell sends none (section 5.8, the status of a tab). Arcade writes none of this itself and does not touch your dotfiles; put one of these in the startup file of your shell. They work with a prompt made by starship too (the `B` mark is added after the prompt is built, so keep the line that adds it last).

For zsh (`~/.zshrc`, after `eval "$(starship init zsh)"` if you use starship):

```zsh
_arcade_precmd() { print -n "\e]133;D;$?\a\e]133;A\a"; }
_arcade_preexec() { print -n "\e]133;C\a"; }
_arcade_prompt_end() { [[ $PS1 == *$'\e]133;B'* ]] || PS1+=$'%{\e]133;B\a%}'; }
precmd_functions=(_arcade_precmd $precmd_functions _arcade_prompt_end)
preexec_functions+=(_arcade_preexec)
```

For bash 4.4 or newer (`~/.bashrc`; the bash 3.2 that comes with macOS has no `PS0`, so install a newer one or use zsh):

```bash
_arcade_precmd() { printf '\e]133;D;%s\a\e]133;A\a' "$?"; }
PROMPT_COMMAND="_arcade_precmd${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
PS1="${PS1}\[\e]133;B\a\]"
PS0='\e]133;C\a'
```

Check it with `printf` or just try it: run a command, enter copy mode (prefix, then `[`) and press `O`: the output of the command is selected. Both snippets are run by Arcade's own tests (zsh and bash) against a pane, so they are known to give the marks Arcade reads.

**5.16 Driving a pane from a script: `list-panes`, `send-keys`, `capture-pane`, `wait-for` and `wait`.** These are for scripts and for programs that run other programs; they add no key and no setting. They talk to the daemon only through its own socket: no network port is opened and no file is written.

*Which pane.* `-t` takes a pane number (`147` or `%147`, the number `arcade list-panes` and `arcade notify list` print), `<session>:<window>` (the pane in focus of that window; the window is its number or its name) or `<session>:<window>.<position>` (the position counted from 0, as `list-panes` says). Without `-t`, the command acts on the pane it runs in (the variable `ARCADE_PANE`), and only when `ARCADE` names the same socket; outside a pane it stops with an error, it never guesses. A name that matches nothing, or several windows, is an error.

*`send-keys`.* Words that are key names are keys, every other word is text; several words are sent one after the other, with no space added (give the space as `Space`, or use `-l` with one word). A key is encoded with the same code as a key you type, for the form the program in the pane asked for (application cursor keys, the kitty keyboard flags), so `Enter`, `Up` and `C-c` give the same bytes as the real keys. `-l` sends every word as text, as it is. `-H` takes bytes in hexadecimal (`-H 1b 5b 41`); a byte string that is not valid UTF-8 text or holds a control character of `U+0080` to `U+009F` is refused. `--paste` sends the words as one paste: wrapped in the paste markers only when the program turned bracketed paste on, and a text that holds a marker cannot close the paste early (the markers are taken out of it). `-N <times>` repeats everything. `--stdin` (with `-l` or `--paste`) takes the text from the standard input. What is sent goes through the same filter as typed keys (section 5.14) and is counted by the key capture, and it counts as typing (a notification that waits for you is taken away). A mistake, such as the key name `C-Foo`, is an error and nothing at all is sent. A command sends at most 4 MiB. What does not fit in the pane's input at once waits, in order, until the program reads it; the command ends when the last byte is in, the daemon stays quick for everyone else, and two commands sent at the same time are never mixed (each goes in as a whole, one after the other). A pane in copy mode receives the keys all the same. When the command ends, a `capture-pane` of the same pane sees everything that was received. A send that waits for the program does not stop the keyboard of the person looking at that pane, and it is dropped, with what is left of it, when the connection of the command closes (the command was killed). `arcade upgrade` is refused, with a line that says why, while a send is still going in, so that the exec never cuts it in two: try again when it has ended.

*`capture-pane`.* Prints what the daemon holds of the pane. `-p` is there for the habit of tmux and changes nothing: the text always goes to the standard output. Lines are cut at their last character: trailing spaces, and empty lines at the bottom of the screen, are dropped (`-N` keeps the spaces the program wrote). `-J` joins the lines that were wrapped. `-S` and `-E` pick the first and last line: 0 is the first line of the screen, negative numbers go into the history (`-S -50`), `-S -` is the start of the history and `-E -` the end of the screen; the default is the screen. `-e` writes the style as escape sequences (colours, bold...; every line starts from the plain style). `-a` reads the screen behind the alternate screen of a program such as `vim` (an error when there is none, and an error that says to try again when the program has written only part of an escape sequence at that moment: the screen is never touched in the middle of one). A wide character or an emoji comes out once.

*`wait-for`.* As in tmux: `wait-for <channel>` waits until another command runs `wait-for -S <channel>`, which lets every command that waits go. A signal that finds nobody waiting is kept once for the next wait. `-L` takes the lock of the channel or waits for it, `-U` lets it go (to the command that waited longest). The lock belongs to the channel, not to the command. A channel name is at most 128 bytes, and at most 256 channels exist at once.

*`wait`.* Waits until the pane does one thing, and exits 0:

| Condition | It ends when | It prints |
|---|---|---|
| `--output <regex>` | a line that matches is printed by the program, after the command began | that line, without the colours |
| `--screen <regex>` | the text on the screen matches (it is looked at once at the start too; with `--fresh` it must stop matching first, so that what was there before does not count) | the line that matched |
| `--notify [<class>]` | a notification comes to the pane (of that class, `info`, `input`, `approval` or `error`, or any) | `<class>`, a tab, and the text |
| `--idle <time>` | the pane has printed nothing for that long | nothing |
| `--exit` | the program in the pane ends | its exit code (129 when the pane was closed under it) |

`--timeout <time>` gives up after that long. `--follow` (with `--output` or `--notify`) does not stop at the first match: every match is printed until the timeout, Ctrl+C, or the end of the pane. A time is `250ms`, `3s`, `1.5s`, `2m`, `1h` or `1d` (a bare number is seconds), at most 7 days. The patterns are regular expressions of the Rust `regex` kind, matched line by line (`--output`) or on the lines of the screen (`--screen`); the time they take is linear in the text, so no pattern can make the daemon spin; a pattern is at most 4096 bytes and must compile to less than 1 MiB.

How it ends is told by the exit code, always with a message on the error output: `0` the condition came true; `1` an error (a bad pattern, no such pane, too many waits); `2` the command was not understood; `3` the pane closed before the condition came true; `4` the daemon stopped (`arcade kill-server`) or went away; `5` the daemon replaced its program (`arcade upgrade`) and the wait did not carry over, so run it again; `124` the time ran out. A wait on `--exit` that sees the pane close answers 0 and prints the code.

*Combining `wait` and `send-keys` without missing the answer.* An answer can come before a `wait` that is started after the `send-keys` is registered, so register first: start `arcade wait ... --ready` in the background, read the line `ready` it prints on its error output (that is when the daemon holds the wait, and nothing the pane prints from then on is missed), and only then run `send-keys`. `--output` sees only lines the program printed after that moment, so an old answer on the screen is not taken for a new one; `--screen --fresh` is the same for what is shown.

```sh
pane=$(arcade list-panes -s work | awk -F'\t' '$5 == 0 {print $1; exit}')
ready=$(mktemp -u) && mkfifo "$ready"
arcade wait -t "$pane" --output '^done: ' --timeout 2m --ready 2> "$ready" &
read -r _ < "$ready"                          # the wait is registered
arcade send-keys -t "$pane" -l 'make test; echo done: $?' && arcade send-keys -t "$pane" Enter
wait %1 && arcade capture-pane -t "$pane" -S -20
rm -f "$ready"
```

*Limits.* At most 256 commands wait at once (waits on panes and on channels together): the next one is refused with exit 1. For `--output` a line is looked at up to its first 16 KiB; the rest of a longer line is not kept (a program that prints a gigabyte with no line break costs the daemon no more memory than one line, and the line is matched once, on its start). A wait on `--output` makes the daemon copy what the pane prints to a thread of its own that matches the lines; measured on a very fast flood of plain text (about 300 MB/s) the pane ran roughly 8 to 12 percent slower while such a wait was registered, and within the noise on slower floods. The daemon does not wake up while nothing happens. A pane that prints faster than that thread can read ends the waits on its output with an error. A wait is dropped the moment its command ends, is killed or loses its connection, and when its pane, window or session closes. A command that is not read fast enough (`--follow` into a pipe nobody reads) is ended with an error when more than 4 MiB wait for it.

**5.17 Making, choosing, renaming, closing and resizing from a script, and asking.** `new-window`, `split-window`, `select-pane`, `select-window`, `rename-window`, `rename-session`, `kill-pane`, `kill-window`, `resize-pane`, `list-sessions`, `list-windows` and `display-message` are spelled as tmux's. Each does what the key of the same name does, through the same code; they add no key and no setting.

*Which target.* A pane is named as in 5.16. A session is its name (`work` or `work:`), `%<pane>` (the session that holds that pane) or `<session>:<window>` (the part before the colon). A window is `<session>:<window>` (a number or a name; nothing after the colon is the window shown), `%<pane>` (the window that holds that pane, as in tmux: a script that kept the pane number from `new-window -P` can `rename-window -t %12 build` or `kill-window -t %12`; a bare number is always a window number), or a bare number or name when the command runs in a pane (then it is a window of that pane's session). With no `-t` the command acts on the pane it runs in; outside a pane it stops with an error and never guesses. `list-windows` without `-t` lists every session.

*Focus.* Without `-d`, a new window is shown and a new pane takes the focus, but only in the session the command names. A command run from a pane of one session never moves the screen of people in another. With `-d` nothing is switched.

*The program.* `<command>...` is run directly; a single word with spaces in it is a shell command line, run by `/bin/sh -c`. Without a command the shell starts, in the directory of the pane (or `-c`). A window made by a command is named after the program unless `-n` is given.

*Formats.* `-F` and `display-message` use `{field}` places filled in for one pane; write `{{` and `}}` for a brace. A field with nothing to say (a pane without a title) is empty, and the text around it stays. A name that is no field is an error. `-P` without `-F` prints `{pane}`: the number to give to `send-keys`, `wait` and `capture-pane`.

```sh
pane=$(arcade split-window -h -l 40% -d -P -c "$PWD" 'make watch')
arcade wait -t "$pane" --output 'ready' --timeout 2m && arcade capture-pane -t "$pane" -S -5
arcade kill-pane -t "$pane"
```

**5.18 The environment of new panes follows the client that attaches.** Every time a client attaches to a session, the variables listed in `[environment] update` take the values that client has, and a variable the client does not have is taken away from the session. Panes made afterwards (new windows and splits) start with that environment, so a new shell after a reattach over SSH sees the new `SSH_AUTH_SOCK`, not a dead one. A shell that is already running is not touched, and a variable that is not on the list stays as it was when the session was made. `arcade show-environment` prints the values; run `eval "$(arcade show-environment -s)"` in a shell that has been alive since before the reattach to refresh it. Without `-t` it speaks of the session of the pane it runs in; outside a pane it needs `-t`.

**5.19 Copying what a pane prints into a command: `pipe-pane`.** `arcade pipe-pane -t 12 'cat >> ~/pane12.log'` writes every byte pane 12 prints to that file, as the program wrote it (colours and control sequences included; `col -b` or `sed` can clean it). `arcade pipe-pane -t 12` stops it. Nothing else changes for the pane: the copy is made by a thread of its own, so a command that reads slowly never slows the pane down. At most 4 MiB wait for the command; bytes that do not fit are dropped, and Arcade says so, never silently: a line in `arcade window log` as soon as the first byte is dropped, and again with the count once there is room, and one line in the copy itself (`[arcade: N bytes of the pane were dropped: the command did not read fast enough]`, before the next bytes that fit). The command ends the copy by ending; a pane that closes ends the command by closing its input, after the command has been given what was left (a command that does not end within 6 seconds is killed). While a pane of a window is copied, the tab shows `[P]`, so you can tell that something is copying your screen. A copy is not kept through `arcade upgrade`: the command sees the end of its input and gets half a second to end by itself, then it is killed with what it started, and the copy has to be started again. The same happens to the commands of `pipe-pane` and of the status bar when the daemon stops: none is left running. `-I` (a command that types into the pane) is not supported; use `send-keys`.

**5.20 The right side of the status bar.** `[status] right = "{cpu} {memory} {load} {time}"` draws that text at the right end of the bar. The fields: `{cpu}` and `{memory}` are percentages of the machine (`{cpu}` shows `--%` until the second look, one interval after start), `{load}` is the one-minute load average, `{time}` is the clock in `time-format`, `{host}` is the machine name, and `{command:<name>}` is the first line a shell command prints (`[status.command.<name>] run = "..."`). A command runs on a thread of its own, at its own `interval` (10 seconds unless set), never twice at once, and is killed after its `timeout` (5 seconds unless set); until it has given a value, and after a failure, the last value stays. The text is looked at every `right-interval` (5 seconds unless set, never under 1) and only the fields the text uses are measured; with `right` empty nothing runs and the daemon has no timer for it. Nothing is measured and no command runs while no client is attached to any session, as tmux runs `#()` only when it draws; the first turn after a client attaches catches up. The right text takes at most a third of the bar and is left out when it would leave the left side less than 24 columns. `{{` and `}}` write a brace. A text with an unknown field, or a `{command:x}` without `[status.command.x]`, is refused when the file is read.

**5.21 A pane that stays after its program ended: `-R`, `[panes] remain-on-exit`, `respawn-pane`, `respawn-window`.** A pane normally closes with its program, so a script that opens a window for a build has nothing left to read. A pane made with `new-window -R` or `split-window -R` (or any pane, with `[panes] remain-on-exit = true`) stays instead. It keeps its screen and its history, and its last line says how the program ended, as tmux's does: `Pane is dead (status 2, Mon Nov 30 20:12:39 2026)` (`signal 9` when a signal ended it). The pane keeps its number, so a script that kept it from `-P` can go on using it:
- `arcade capture-pane -t <pane> -p` reads what the program printed. `arcade wait -t <pane> --exit` prints the code the program ended with, and prints it at once when it ended already. `--screen` looks at the final screen once; `--output`, `--idle` and `--notify` end with code 3 and a message, since nothing more can come. `send-keys` and `pipe-pane` refuse a dead pane.
- `arcade list-panes` says `dead:<code>` in its last column (`--json`: `"dead":true,"exit_status":2`; the status is `null` when the system gave none).
- A key typed by a person in a dead pane closes it, since no program is left to take the key (the prefix key and the commands after it work as always). `arcade kill-pane` closes it too. A dead pane costs nothing while it waits: the daemon does not read from it, and it is kept through `arcade upgrade`.
- `arcade respawn-pane -t <pane>` starts the program of a dead pane again, in the same place with the same number: the command it was made with, or the one given, in the directory it was made with or the one `-c` gives. The screen and the history start over. A pane whose program still runs needs `-k`, which ends that program first (a wait on it gets code 137). `arcade respawn-window -t <window>` does it for every pane of a window; a command can be given only when the window has one pane. Without `-k` it refuses a window that still runs a program.
- `new-window`/`split-window` make a pane that stays only with `-R` or the setting, so nothing changes for anyone who does not ask. When the server stops, panes that stayed go with it.

**5.22 Numbers over the panes: prefix, then `Q` (`pane.display-numbers`).** For a moment each pane of the window you look at has one large number in its middle, in the focus colour on the pane in focus. The numbers are `0` to `9` and then `a` to `z`, in the order of the position column of `arcade list-panes`, so a window holds at most 36 numbered panes (a zoomed window shows only the pane that is shown, with its own number). A pane too small for a large number gets one character. Type a number (a letter in either case) and the focus goes to that pane, unzooming a zoomed window. Any other key, a mouse press or a paste only closes the numbers and is not given to the pane; `Esc` too. They close by themselves after `[panes] display-time`, and the daemon wakes up only for that one moment: nothing is drawn or waited for once they are gone. The key is `Q` because tmux's `q` already clears a notification here and `=` evens the layout; it is free with `hjkl` and with `hnei` as the movement keys.

**5.23 Buffers: `list-buffers`, `show-buffer`, `set-buffer`, `delete-buffer`, `paste-buffer` and prefix then `b`.** Every copy (copy mode, a pane that writes to the clipboard, the pane info) is also kept as a buffer inside the daemon, under a name (`buffer0000`, `buffer0001`, and so on, counting up), and the newest buffer is what prefix then `]` pastes. At most **50 buffers** are kept: when a new one would be the fifty-first, the oldest buffer with an automatic name goes (a buffer you named is never dropped on its own, and when all fifty have names `set-buffer` says so and asks you to delete one). A buffer holds at most **4 MiB**; a bigger copy still goes to the clipboard the way `[clipboard]` says, and the bar says it was too large to keep as a buffer. Buffers are kept through `arcade upgrade`.
- `arcade list-buffers` prints one line each, newest first, as tmux does: `buffer0003: 12 bytes: "echo hello"`; the text is cut after 50 characters (`...`) and a line break, tab or control character is written as `\n`, `\t`, `\x1b`. `--json` gives `[{"name":...,"bytes":...,"sample":...}]`.
- `arcade show-buffer [-b <name>]` prints a buffer as it is (the newest without `-b`); `arcade delete-buffer [-b <name>]` takes one away.
- `arcade set-buffer [-b <name>] [-a] <text>` makes a buffer; `--stdin` reads the text from the standard input instead. A name that exists is replaced, `-a` adds to it instead. A name is 1 to 128 characters with no control character.
- `arcade paste-buffer [-t <pane>] [-b <name>] [-p] [-r] [-d]` types a buffer into a pane (the newest without `-b`). A line break is typed as Return, as tmux does; `-r` keeps it as a line break. `-p` sends the text as a paste, wrapped in the brackets of a bracketed paste only when the program in the pane asked for them. `-d` deletes the buffer after. It refuses a pane whose program ended.
- **The list.** Prefix then `b` opens a list of the buffers, newest first, each line with the name, the size in bytes and the start of the text; the filter looks in the whole text. `Enter` pastes the chosen buffer as a paste into the pane in focus, `Delete` takes it away (the list closes when none is left), `Ctrl+y` copies it out to the clipboard the way a copy does, without making a new buffer, and `Esc` closes. The key is `b` because tmux's `=` evens the layout here; it is free with `hjkl` and with `hnei`.
- Not like tmux: `show-buffer` and `list-buffers` take no `-F` format; `set-buffer` has no `-n` (rename) or `-w` (send to the clipboard); `paste-buffer` has no `-s` separator, and the limit of 50 is fixed (tmux's `buffer-limit` can be set).

**5.24 Popups: `arcade popup`, `popup.open`, `popup.toggle` (prefix then `.`), `popup.close` (prefix then `P`).** A popup is a floating pane with a frame and a title, drawn over the window you look at. It is a real pane: `arcade list-panes` lists it after the panes of the window (its last column says `popup`, and its size is the size inside the frame), and `capture-pane`, `send-keys` and `wait` work on it by its number, so a script can open one with `arcade popup -P -t <pane> <command>` and then wait for it.
- **Size and place.** `-w` and `-h` are a number of cells or a percentage of the window (`40%`), 50% each by default; `-x` and `-y` are the column and row of the top left corner within the window, centred by default. A popup never sticks out of the window and is never smaller than its frame and one cell. It follows the window when the terminal changes size. A window has one popup at a time.
- **While it stands.** What you type, and what you paste, goes to the program in the popup; so does the mouse inside it, when that program asked for the mouse. A click outside the popup is not given to anything. The prefix table and the direct table still work, except the commands of the pane underneath (`pane.*`, `copy.*`, `window.layout-*`), which say `a popup is open: close it first`. The frame is drawn in the colours of the lists (section 3.4).
- **Hiding it: prefix then `.` (`popup.toggle`).** The same key opens a shell in a popup when the window has none (in the folder of the pane in focus), hides the popup when it is shown, and shows it again when it is hidden, as it was. A hidden popup is not drawn and takes no keys, but what runs in it goes on: start a long command, hide the popup, and go on working in the pane. The tab of its window shows `[H]` while it is hidden, and when a long command ends in it the tab shows the mark of a finished command (`●`, see `[status] finished-after`; it needs the shell prompt marks of section 5.15), even on the tab you look at, since you cannot see the popup; showing the popup takes the mark away. Each window has its own popup. While it is hidden, the commands of the panes work as without a popup, and `popup.open` or `arcade popup` over that window say to show it or close it first. `popup.toggle` takes a command too, run in place of the shell when it opens one, for example `"." = "popup.toggle htop"` under `[keys.prefix]`.
- **Closing it.** Prefix then `P` (the command `popup.close`) closes it, shown or hidden, and ends what runs in it; the key is not `Esc` because `Esc` belongs to the program in the popup. Typing `exit` in the shell of a popup closes it too. With `-E` it also closes by itself when the command ends, whatever its status. Without `-E` it closes when the command succeeded, and when it failed it stays with what it printed and a last line `Pane is dead (status 1, ...)` (as in section 5.21), until a key is typed in it or it is closed. It also closes when the window is closed and when `arcade upgrade` runs (a popup is not carried over an upgrade, and the window under it is as it was: a command still running in a popup ends there). When you detach or switch to another session it is hidden, not closed, and what runs in it goes on.
- **`popup.open`** is a named command with no default key: `arcade run popup.open htop` opens one over the window of the pane you are in (half the window, centred, as without `-E`), and a key of your own can be bound to it, for example `"p" = "popup.open htop"` under `[keys.prefix]`.
- Not like tmux: `arcade popup` comes back at once (tmux's `display-popup` waits until it is closed); use `arcade wait -t <pane> --exit` to wait for the end. `-E` closes on any end (tmux's `-EE` closes only on success). There are no `-b`, `-B`, `-C`, `-e`, `-s` and `-S`, and `-x` and `-y` take cells only, not `C`, `P`, `R` or `M`.

**5.25 Images in a pane (yazi previews): `[terminal] allow-images`.** Off by default; nothing changes for you until you turn it on (the command `arcade.reload-config` takes a change up without restarting). It is for a terminal that draws images with the kitty graphics protocol, such as Ghostty and kitty, and for programs that use its *unicode placeholder* form, such as yazi on Ghostty (yazi picks it by itself when `TERM_PROGRAM=ghostty`, which Arcade passes into the panes; see `[environment] update`). How it works: the program sends the image with a virtual placement, then prints ordinary characters (`U+10EEEE` with marks, in a colour that names the image); the terminal draws the image over those characters. Arcade passes the image to the terminal and draws the characters as the text of the pane, so the image is cut to the pane, never covers another pane, is hidden with the window and comes back with it. What Arcade passes on is checked first: only an image with a virtual placement, sent directly (not by naming a file or shared memory on the machine), with a number the program chose; a command that deletes everything is turned into deleting the images of that pane only; a display at the cursor, a deletion by position, a query and animation are dropped. Arcade also tells the terminal never to answer, since an answer would arrive as typed keys. Only a fixed list of keys is passed for each kind of command, and a command that repeats a key is dropped. Image numbers belong to the pane that first used them, and another pane cannot send, place or delete them. An image sent in pieces is held and passed whole when its last piece arrives (up to 8 MiB for a pane), and images are not passed while more than 4 MiB is waiting for a client that does not read. A pane keeps at most 64 images at the terminal, and when a pane closes, the client leaves or moves to another session, or you turn the setting off, Arcade takes the images back from the terminal that was sent them. Limits: a client that attaches after an image was sent does not have it until the program sends it again (yazi does at every new preview); programs that draw at the cursor (for example `kitten icat` without `--unicode-placeholder`) show nothing; there is no passthrough of arbitrary escape sequences as tmux's `allow-passthrough` has; Arcade does not set `TMUX` or answer as tmux, so programs that look for tmux do not take that path.

**5.26 Typing into every pane of a window: prefix, then `B` (`window.broadcast`).** For running the same command on several machines at once (one `ssh` per pane), as tmux's `synchronize-panes`. It is off in every window until you turn it on, and it belongs to the window: other windows go on as before. While it is on, every key you type into the pane in focus and every paste from the terminal go to each pane of the window too, each in the form its own program asked for; the tab shows `[B]` and the dividers that are not the focused pane's turn orange, so the panes themselves tell you that typing goes everywhere. Pressing the key again turns it off; the status bar says each time where typing goes now. Left out: a pane in copy mode (its keys would move its view, and you do not see the program behind it), a pane whose program has ended, and a popup (what you type into a popup stays in it). A pane that a zoom hides still gets what you type, as in tmux: the `[Z]` and `[B]` together on the tab say so. Only typing is sent: the mouse, prefix then `]` (paste a buffer), and `arcade send-keys` go to one pane as always. The broadcast is kept through `arcade upgrade`.

**5.27 Zoom and zen mode: prefix, then `z` and `Z`.**
- **Zoom** (`z`, `pane.zoom`) gives the focused pane the whole window, as before, with a frame around it in the focus colour (the accent mauve) and the word `zoom` on its top edge, so a zoomed pane is not taken for a window of one pane. The frame takes one row and one column on each side; in a window too small for a frame and a pane inside, the pane has the whole window. The tab still shows `[Z]`.
- **Zen mode** (`Z`, `pane.zen`) shows nothing but the program: the status bar goes, and the focused pane fills the whole terminal, with no divider and no frame (a zoom draws none while zen mode is on). The same key brings back the bar and the window as they were. It belongs to the session, not to one window: the window you switch to, or make, is in zen mode too, and a pane that gets the focus gets the whole terminal. The keys work as always, including the prefix; while zen mode is on, what the bar would show (the prefix waiting, a message, the tabs and their marks) is not seen. Popups and the lists still open over the pane. Zen mode is kept through `arcade upgrade`.

## 6. Not built yet

Things that belong to Phase 1 or to the design but are not in the current build:

- For after Phase 1: several clients on one session (a second client entering replaces the first), saving and restoring sessions after the daemon stops, themes.
