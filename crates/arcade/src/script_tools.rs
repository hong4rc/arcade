//! The commands that make, choose, rename, close and resize windows and panes from outside, and
//! the ones that list and ask: `new-window`, `split-window`, `select-pane`, `select-window`,
//! `rename-window`, `rename-session`, `kill-pane`, `kill-window`, `resize-pane`,
//! `list-sessions`, `list-windows` and `display-message`. They are named and spelled as tmux's.
//! Each is one request to the daemon (`script.<verb>`, or `session.list`), which does what the
//! key of the same name does.

use std::path::Path;

use crate::notify::json_text;
use crate::pane_tools::{Parsed, emit, own_pane, parse_options, request, target};

fn fail(message: &str) -> u8 {
    eprintln!("arcade: {message}");
    1
}

fn usage(message: &str) -> u8 {
    crate::usage_error(message)
}

/// Send `script.<verb>` and give back its text, or the code to end with.
fn call(socket: &Path, verb: &str, args: Vec<String>) -> Result<String, u8> {
    match request(socket, &format!("script.{verb}"), args) {
        Ok(reply) if reply.ok => Ok(reply.text),
        Ok(reply) => Err(fail(reply.text.trim_end())),
        Err(e) => Err(fail(&e)),
    }
}

fn parse(args: &[String], flags: &[&str], values: &[&str]) -> Result<Parsed, u8> {
    parse_options(args, flags, values).map_err(|e| usage(&e))
}

/// The pane the command runs in, when there is one, for the commands that may name a session
/// or a window instead.
fn own_arg(socket: &Path, args: &mut Vec<String>) {
    if let Ok(pane) = own_pane(socket) {
        args.push(format!("own={pane}"));
    }
}

fn absolute(dir: &str) -> Result<String, String> {
    std::path::absolute(dir)
        .map(|p| p.display().to_string())
        .map_err(|e| format!("{dir}: {e}"))
}

/// The options both makers share: `-c`, `-d`, `-P`, `-F`, and the program to run.
fn maker_args(parsed: &Parsed, args: &mut Vec<String>) -> Result<(), u8> {
    if let Some(dir) = parsed.value("-c") {
        args.push(format!("dir={}", absolute(dir).map_err(|e| fail(&e))?));
    }
    if parsed.has("-d") {
        args.push("detach=1".to_string());
    }
    if parsed.has("-R") {
        args.push("remain=1".to_string());
    }
    if parsed.value("-F").is_some() && !parsed.has("-P") {
        return Err(usage("-F goes with -P"));
    }
    args.push(format!("format={}", parsed.value("-F").unwrap_or("{pane}")));
    args.push("--".to_string());
    args.extend(parsed.rest.iter().cloned());
    Ok(())
}

fn print_made(parsed: &Parsed, text: &str) {
    if parsed.has("-P") {
        emit(format!("{text}\n").as_bytes());
    }
}

/// `arcade new-window [-t <session>] [-n <name>] [-c <directory>] [-d] [-R] [-P [-F <format>]] [<command>...]`
pub fn new_window(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-d", "-P", "-R"], &["-t", "-n", "-c", "-F"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let mut request_args = Vec::new();
    if let Some(session) = parsed.value("-t") {
        request_args.push(format!("target={session}"));
    }
    own_arg(socket, &mut request_args);
    if let Some(name) = parsed.value("-n") {
        request_args.push(format!("name={name}"));
    }
    if let Err(code) = maker_args(&parsed, &mut request_args) {
        return code;
    }
    match call(socket, "new-window", request_args) {
        Ok(text) => {
            print_made(&parsed, &text);
            0
        }
        Err(code) => code,
    }
}

/// `arcade split-window [-t <pane>] [-h | -v] [-l <size>] [-c <directory>] [-d] [-R] [-P [-F <format>]] [<command>...]`
pub fn split_window(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(
        args,
        &["-h", "-v", "-d", "-P", "-R"],
        &["-t", "-l", "-c", "-F"],
    ) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if parsed.has("-h") && parsed.has("-v") {
        return usage("-h and -v cannot be used together");
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![
        format!("target={pane}"),
        format!("axis={}", if parsed.has("-h") { "h" } else { "v" }),
    ];
    if let Some(size) = parsed.value("-l") {
        request_args.push(format!("size={size}"));
    }
    if let Err(code) = maker_args(&parsed, &mut request_args) {
        return code;
    }
    match call(socket, "split-window", request_args) {
        Ok(text) => {
            print_made(&parsed, &text);
            0
        }
        Err(code) => code,
    }
}

/// A command with a pane target and nothing else: `select-pane`, `kill-pane`.
fn pane_only(socket: &Path, verb: &str, args: &[String]) -> u8 {
    let parsed = match parse(args, &[], &["-t"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage(&format!("{verb} takes no arguments besides -t"));
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    match call(socket, verb, vec![format!("target={pane}")]) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

pub fn select_pane(socket: &Path, args: &[String]) -> u8 {
    pane_only(socket, "select-pane", args)
}

pub fn kill_pane(socket: &Path, args: &[String]) -> u8 {
    pane_only(socket, "kill-pane", args)
}

/// A command with a window or session target and a name, or nothing else.
fn named(socket: &Path, verb: &str, args: &[String], needs_name: bool) -> u8 {
    let parsed = match parse(args, &[], &["-t"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let mut request_args = Vec::new();
    if let Some(t) = parsed.value("-t") {
        request_args.push(format!("target={t}"));
    }
    own_arg(socket, &mut request_args);
    match (needs_name, parsed.rest.as_slice()) {
        (true, [name]) => request_args.push(format!("name={name}")),
        (true, _) => return usage(&format!("{verb} needs one name")),
        (false, []) => {}
        (false, _) => return usage(&format!("{verb} takes no arguments besides -t")),
    }
    match call(socket, verb, request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

pub fn select_window(socket: &Path, args: &[String]) -> u8 {
    named(socket, "select-window", args, false)
}

pub fn kill_window(socket: &Path, args: &[String]) -> u8 {
    named(socket, "kill-window", args, false)
}

pub fn rename_window(socket: &Path, args: &[String]) -> u8 {
    named(socket, "rename-window", args, true)
}

pub fn rename_session(socket: &Path, args: &[String]) -> u8 {
    named(socket, "rename-session", args, true)
}

/// `arcade resize-pane [-t <pane>] [-x <columns>] [-y <rows>] [-L | -R | -U | -D [<cells>]] [-Z]`
pub fn resize_pane(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-L", "-R", "-U", "-D", "-Z"], &["-t", "-x", "-y"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let directions: Vec<&str> = ["L", "R", "U", "D"]
        .into_iter()
        .filter(|d| parsed.has(&format!("-{d}")))
        .collect();
    if directions.len() > 1 {
        return usage("only one of -L, -R, -U and -D");
    }
    if parsed.has("-Z")
        && (!directions.is_empty() || parsed.value("-x").is_some() || parsed.value("-y").is_some())
    {
        return usage("-Z goes alone");
    }
    if parsed.rest.len() > 1 || (!parsed.rest.is_empty() && directions.is_empty()) {
        return usage("a number of cells goes with -L, -R, -U or -D");
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![format!("target={pane}")];
    if parsed.has("-Z") {
        request_args.push("zoom=1".to_string());
    }
    for (flag, key) in [("-x", "x"), ("-y", "y")] {
        if let Some(v) = parsed.value(flag) {
            request_args.push(format!("{key}={v}"));
        }
    }
    if let Some(d) = directions.first() {
        request_args.push(format!("direction={d}"));
        if let Some(n) = parsed.rest.first() {
            request_args.push(format!("amount={n}"));
        }
    }
    match call(socket, "resize-pane", request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// `arcade list-sessions [--json]`: name, windows, panes, attached.
pub fn list_sessions(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["--json"], &[]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("list-sessions takes no arguments besides --json");
    }
    let reply = match request(socket, "session.list", Vec::new()) {
        Ok(r) if r.ok => r,
        Ok(r) => return fail(r.text.trim_end()),
        Err(e) => return fail(&e),
    };
    // The name comes first and may hold a tab: the four numbers are counted from the end.
    let rows: Vec<(String, Vec<u64>)> = reply
        .text
        .lines()
        .filter_map(|line| {
            let mut parts: Vec<&str> = line.rsplitn(5, '\t').collect();
            if parts.len() != 5 {
                return None;
            }
            parts.reverse();
            let numbers = parts[1..]
                .iter()
                .map(|p| p.parse().unwrap_or(0))
                .collect::<Vec<u64>>();
            Some((parts[0].replace('\t', " "), numbers))
        })
        .collect();
    let mut out = String::new();
    // The numbers are: id, attached, windows, panes.
    if parsed.has("--json") {
        let items: Vec<String> = rows
            .iter()
            .map(|(name, n)| {
                format!(
                    "{{\"session\":{},\"id\":{},\"attached\":{},\"windows\":{},\"panes\":{}}}",
                    json_text(name),
                    n[0],
                    n[1] == 1,
                    n[2],
                    n[3]
                )
            })
            .collect();
        out = format!("[{}]\n", items.join(","));
    } else {
        for (name, n) in rows {
            out.push_str(&format!(
                "{name}\t{}\t{}\t{}\n",
                n[2],
                n[3],
                if n[1] == 1 { "attached" } else { "" }
            ));
        }
    }
    emit(out.as_bytes());
    0
}

/// `arcade list-windows [-t <session>] [--json]`: session, number, name, panes, shown.
pub fn list_windows(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["--json"], &["-t"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("list-windows takes no arguments besides its options");
    }
    let mut request_args = Vec::new();
    if let Some(t) = parsed.value("-t") {
        request_args.push(format!("target={t}"));
    }
    let text = match call(socket, "list-windows", request_args) {
        Ok(t) => t,
        Err(code) => return code,
    };
    let rows: Vec<Vec<&str>> = text
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|f| f.len() == 5)
        .collect();
    let mut out = String::new();
    if parsed.has("--json") {
        let items: Vec<String> = rows
            .iter()
            .map(|f| {
                format!(
                    "{{\"session\":{},\"window\":{},\"name\":{},\"panes\":{},\"shown\":{}}}",
                    json_text(f[0]),
                    f[1].parse::<u64>().unwrap_or(0),
                    json_text(f[2]),
                    f[3].parse::<u64>().unwrap_or(0),
                    f[4] == "1"
                )
            })
            .collect();
        out = format!("[{}]\n", items.join(","));
    } else {
        for f in rows {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                f[0],
                f[1],
                f[2],
                f[3],
                if f[4] == "1" { "*" } else { "" }
            ));
        }
    }
    emit(out.as_bytes());
    0
}

/// `arcade display-message -p [-t <pane>] <format>`
pub fn display_message(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-p"], &["-t"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.has("-p") {
        return usage("display-message needs -p: Arcade has no message line to show it on");
    }
    let [format] = parsed.rest.as_slice() else {
        return usage("display-message needs one format");
    };
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    match call(
        socket,
        "display",
        vec![format!("target={pane}"), format!("format={format}")],
    ) {
        Ok(text) => {
            emit(format!("{text}\n").as_bytes());
            0
        }
        Err(code) => code,
    }
}

/// `arcade show-environment [-t <session>] [-s]`: what the variables of `[environment] update`
/// are in a session now. `-s` prints shell commands that set them.
pub fn show_environment(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-s"], &["-t"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("show-environment takes no arguments besides -t and -s");
    }
    let mut request_args = Vec::new();
    if let Some(t) = parsed.value("-t") {
        request_args.push(format!("target={t}"));
    }
    own_arg(socket, &mut request_args);
    if parsed.has("-s") {
        request_args.push("shell=1".to_string());
    }
    match call(socket, "environment", request_args) {
        Ok(text) => {
            emit(text.as_bytes());
            0
        }
        Err(code) => code,
    }
}

/// `arcade pipe-pane [-t <pane>] [-o] [<shell command>]`: a copy of what the pane prints goes to
/// the command; without a command the copy stops.
pub fn pipe_pane(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-o", "-O", "-I"], &["-t"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if parsed.has("-I") {
        return usage(
            "-I is not supported: a command cannot type into a pane this way (use send-keys)",
        );
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![format!("target={pane}")];
    if parsed.has("-o") {
        request_args.push("only=1".to_string());
    }
    request_args.push("--".to_string());
    request_args.extend(parsed.rest.iter().cloned());
    match call(socket, "pipe-pane", request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// `arcade respawn-pane [-t <pane>] [-k] [-c <directory>] [<command>...]`
pub fn respawn_pane(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-k"], &["-t", "-c"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    respawn(
        socket,
        "respawn-pane",
        &parsed,
        vec![format!("target={pane}")],
    )
}

/// `arcade respawn-window [-t <window>] [-k] [-c <directory>] [<command>...]`
pub fn respawn_window(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-k"], &["-t", "-c"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let mut request_args = Vec::new();
    if let Some(t) = parsed.value("-t") {
        request_args.push(format!("target={t}"));
    }
    own_arg(socket, &mut request_args);
    respawn(socket, "respawn-window", &parsed, request_args)
}

fn respawn(socket: &Path, verb: &str, parsed: &Parsed, mut request_args: Vec<String>) -> u8 {
    if parsed.has("-k") {
        request_args.push("kill=1".to_string());
    }
    if let Some(dir) = parsed.value("-c") {
        match absolute(dir) {
            Ok(d) => request_args.push(format!("dir={d}")),
            Err(e) => return fail(&e),
        }
    }
    request_args.push("--".to_string());
    request_args.extend(parsed.rest.iter().cloned());
    match call(socket, verb, request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// `arcade list-buffers [--json]`: the buffers, the newest first, as `<name>: <bytes> bytes: "<start>"`.
pub fn list_buffers(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["--json"], &[]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("list-buffers takes no arguments besides its options");
    }
    let text = match call(socket, "list-buffers", Vec::new()) {
        Ok(t) => t,
        Err(code) => return code,
    };
    let rows: Vec<Vec<&str>> = text
        .lines()
        .map(|l| l.splitn(3, '\t').collect::<Vec<_>>())
        .filter(|f| f.len() == 3)
        .collect();
    let out = if parsed.has("--json") {
        let items: Vec<String> = rows
            .iter()
            .map(|f| {
                format!(
                    "{{\"name\":{},\"bytes\":{},\"sample\":{}}}",
                    json_text(f[0]),
                    f[1].parse::<u64>().unwrap_or(0),
                    json_text(f[2])
                )
            })
            .collect();
        format!("[{}]\n", items.join(","))
    } else {
        rows.iter()
            .map(|f| format!("{}: {} bytes: \"{}\"\n", f[0], f[1], f[2]))
            .collect()
    };
    emit(out.as_bytes());
    0
}

/// The buffer of `-b`, as the field of a request.
fn buffer_arg(parsed: &Parsed, request_args: &mut Vec<String>) {
    if let Some(name) = parsed.value("-b") {
        request_args.push(format!("buffer={name}"));
    }
}

/// `arcade show-buffer [-b <name>]`: the text of a buffer (the newest), as it is.
pub fn show_buffer(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &[], &["-b"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("show-buffer takes no arguments besides its options");
    }
    let mut request_args = Vec::new();
    buffer_arg(&parsed, &mut request_args);
    match call(socket, "show-buffer", request_args) {
        Ok(text) => {
            emit(text.as_bytes());
            0
        }
        Err(code) => code,
    }
}

const BUFFER_STDIN_LIMIT: u64 = 4 * 1024 * 1024 + 1;

/// `arcade set-buffer [-b <name>] [-a] [--stdin | <text>]`: make a buffer, or add to one with `-a`.
pub fn set_buffer(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-a", "--stdin"], &["-b"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let text = if parsed.has("--stdin") {
        if !parsed.rest.is_empty() {
            return usage("--stdin and a text cannot be used together");
        }
        let mut bytes = Vec::new();
        if let Err(e) = std::io::Read::read_to_end(
            &mut std::io::Read::take(std::io::stdin().lock(), BUFFER_STDIN_LIMIT),
            &mut bytes,
        ) {
            return fail(&format!("cannot read the standard input: {e}"));
        }
        if bytes.len() as u64 >= BUFFER_STDIN_LIMIT {
            return fail("the standard input is too long: at most 4 MiB in a buffer");
        }
        match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(_) => return fail("the standard input is not UTF-8 text"),
        }
    } else {
        match &parsed.rest[..] {
            [one] => one.clone(),
            [] => return usage("set-buffer needs a text (or --stdin)"),
            _ => return usage("set-buffer takes one text: put it in quotes"),
        }
    };
    let mut request_args = Vec::new();
    buffer_arg(&parsed, &mut request_args);
    if parsed.has("-a") {
        request_args.push("append=1".to_string());
    }
    request_args.push("--".to_string());
    request_args.push(text);
    match call(socket, "set-buffer", request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// `arcade delete-buffer [-b <name>]`: take a buffer away (the newest without a name).
pub fn delete_buffer(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &[], &["-b"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("delete-buffer takes no arguments besides its options");
    }
    let mut request_args = Vec::new();
    buffer_arg(&parsed, &mut request_args);
    match call(socket, "delete-buffer", request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// `arcade paste-buffer [-t <pane>] [-b <name>] [-p] [-r] [-d]`: type a buffer into a pane.
pub fn paste_buffer(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(args, &["-p", "-r", "-d"], &["-t", "-b"]) {
        Ok(p) => p,
        Err(code) => return code,
    };
    if !parsed.rest.is_empty() {
        return usage("paste-buffer takes no arguments besides its options");
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![format!("target={pane}")];
    buffer_arg(&parsed, &mut request_args);
    for (flag, field) in [("-p", "bracketed=1"), ("-r", "raw=1"), ("-d", "delete=1")] {
        if parsed.has(flag) {
            request_args.push(field.to_string());
        }
    }
    match call(socket, "paste-buffer", request_args) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// `arcade popup [-t <pane>] [-w <width>] [-h <height>] [-x <column>] [-y <row>] [-d <directory>] [-T <title>] [-E] [-P] [<command>...]`:
/// a floating pane over the window of the pane, which takes the keys and the mouse until it is
/// closed. The width and height are cells or a percentage (50% each by default); the position is
/// centred by default. It comes back at once; `-P` prints the number of the popup's pane.
pub fn popup(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse(
        args,
        &["-E", "-P"],
        &["-t", "-w", "-h", "-x", "-y", "-d", "-T"],
    ) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![format!("target={pane}")];
    for (flag, field) in [("-w", "width"), ("-h", "height"), ("-x", "x"), ("-y", "y")] {
        if let Some(v) = parsed.value(flag) {
            request_args.push(format!("{field}={v}"));
        }
    }
    if let Some(dir) = parsed.value("-d") {
        match absolute(dir) {
            Ok(d) => request_args.push(format!("dir={d}")),
            Err(e) => return fail(&e),
        }
    }
    if let Some(title) = parsed.value("-T") {
        request_args.push(format!("title={title}"));
    }
    if parsed.has("-E") {
        request_args.push("close=1".to_string());
    }
    request_args.push("--".to_string());
    request_args.extend(parsed.rest.iter().cloned());
    match call(socket, "popup", request_args) {
        Ok(text) => {
            if parsed.has("-P") {
                emit(format!("{text}\n").as_bytes());
            }
            0
        }
        Err(code) => code,
    }
}
