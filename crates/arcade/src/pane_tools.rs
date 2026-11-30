//! The commands that act on a pane from outside it, for scripts and for a program in another
//! pane: `list-panes`, `capture-pane`, `send-keys`, `wait-for` and `wait`. They are named as tmux
//! names them. Each one is a request to the daemon over the socket; none writes a file or opens
//! a port.

use std::io::Write;
use std::path::Path;

use arcade_proto::wait::{EXIT_DAEMON_GONE, EXIT_ERROR, READY, TEXT};
use arcade_proto::{ClientMessage, ServerMessage};

use crate::connection::{
    ConnectError, Connection, Handshake, connect, handshake, mismatch_message,
};
use crate::notify::json_text;

/// What the options of a command said.
#[derive(Default)]
pub struct Parsed {
    /// The flags without a value that were given, in order.
    pub flags: Vec<String>,
    /// The options with a value, in order.
    pub values: Vec<(String, String)>,
    /// What is left: not an option.
    pub rest: Vec<String>,
}

impl Parsed {
    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Read options the way `tmux` does: single letters that may be put together (`-pJ`), a value as
/// the next word or attached (`-S -5`, `-S-5`), long names with two dashes, `--` to end the
/// options. The first word that is not an option and every word after it is left alone.
/// `flags` and `values` list the letters (as `-p`) and long names (as `--json`) that are known.
pub fn parse_options(args: &[String], flags: &[&str], values: &[&str]) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    let mut at = 0;
    while at < args.len() {
        let word = &args[at];
        if word == "--" {
            at += 1;
            break;
        }
        if word == "-" || !word.starts_with('-') {
            break;
        }
        at += 1;
        if let Some(long) = word.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((n, v)) => (format!("--{n}"), Some(v.to_string())),
                None => (word.clone(), None),
            };
            if flags.contains(&name.as_str()) && inline.is_none() {
                parsed.flags.push(name);
            } else if values.contains(&name.as_str()) {
                let value = match inline {
                    Some(v) => v,
                    None => {
                        let v = args
                            .get(at)
                            .cloned()
                            .ok_or_else(|| format!("{name} needs a value"))?;
                        at += 1;
                        v
                    }
                };
                parsed.values.push((name, value));
            } else {
                return Err(format!("unknown option {word}"));
            }
            continue;
        }
        // Letters: `-pJ`, or a letter that takes a value.
        let letters: Vec<char> = word[1..].chars().collect();
        let mut index = 0;
        while index < letters.len() {
            let name = format!("-{}", letters[index]);
            index += 1;
            if flags.contains(&name.as_str()) {
                parsed.flags.push(name);
            } else if values.contains(&name.as_str()) {
                let attached: String = letters[index..].iter().collect();
                let value = if attached.is_empty() {
                    let v = args
                        .get(at)
                        .cloned()
                        .ok_or_else(|| format!("{name} needs a value"))?;
                    at += 1;
                    v
                } else {
                    attached
                };
                parsed.values.push((name, value));
                break;
            } else {
                return Err(format!("unknown option {name}"));
            }
        }
    }
    parsed.rest = args[at..].to_vec();
    Ok(parsed)
}

/// Connect and say hello. A daemon of another protocol version is told as the other commands
/// tell it.
pub fn open(socket: &Path) -> Result<Connection, String> {
    let stream = connect(socket).map_err(|e| match e {
        ConnectError::NoServer => format!("no server running on {}", socket.display()),
        ConnectError::Other(message) => message,
    })?;
    match handshake(stream)? {
        Handshake::Ok(connection) => Ok(connection),
        Handshake::Mismatch { daemon, client, .. } => Err(mismatch_message(daemon, client)),
    }
}

/// What a request came back with: the answer, and the bytes the daemon sent ahead of it.
pub struct Reply {
    pub ok: bool,
    pub text: String,
    pub streamed: Vec<u8>,
}

/// Send one named command and wait for the answer.
pub fn request(socket: &Path, name: &str, args: Vec<String>) -> Result<Reply, String> {
    let mut connection = open(socket)?;
    connection.send(&ClientMessage::Command {
        name: name.to_string(),
        args,
    })?;
    let mut streamed = Vec::new();
    loop {
        match connection.receive()? {
            Some(ServerMessage::CommandResult { ok, output }) => {
                return Ok(Reply {
                    ok,
                    text: output,
                    streamed,
                });
            }
            Some(ServerMessage::Output(bytes)) => streamed.extend_from_slice(&bytes),
            Some(_) => {}
            None => return Err("the daemon closed the connection without an answer".to_string()),
        }
    }
}

/// Write to the standard output. `false` when the reader has gone (a closed pipe): the command
/// then ends quietly.
pub fn emit(bytes: &[u8]) -> bool {
    let mut out = std::io::stdout().lock();
    out.write_all(bytes).and_then(|()| out.flush()).is_ok()
}

fn fail(message: &str) -> u8 {
    eprintln!("arcade: {message}");
    EXIT_ERROR
}

fn usage(message: &str) -> u8 {
    crate::usage_error(message)
}

/// The pane a command without `-t` acts on: the one the command runs in. Outside every pane, or
/// in a pane of another Arcade than the one the socket reaches, there is none: guessing would
/// send keys to the wrong place.
pub fn own_pane(socket: &Path) -> Result<String, String> {
    let pane = std::env::var("ARCADE_PANE").ok().filter(|p| !p.is_empty());
    let Some(pane) = pane else {
        return Err(
            "no pane to act on: give -t <pane>, or run this inside an Arcade pane".to_string(),
        );
    };
    let same = std::env::var_os("ARCADE").is_some_and(|v| v == socket.as_os_str());
    if !same {
        return Err(
            "this shell is in a pane of another Arcade than the one the socket reaches: give -t <pane>"
                .to_string(),
        );
    }
    Ok(pane)
}

/// The pane of `-t`, or else the pane the command runs in.
pub fn target(socket: &Path, given: Option<&str>) -> Result<String, String> {
    match given {
        Some(t) => Ok(t.to_string()),
        None => own_pane(socket),
    }
}

/// `arcade list-panes [-s <session>] [-t <window>] [--json]`
pub fn list_panes(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse_options(args, &["--json"], &["-s", "-t"]) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    if !parsed.rest.is_empty() {
        return usage("list-panes takes no arguments besides its options");
    }
    let mut request_args = Vec::new();
    if let Some(session) = parsed.value("-s") {
        request_args.push(format!("session={session}"));
    }
    if let Some(window) = parsed.value("-t") {
        request_args.push(format!("window={window}"));
    }
    let reply = match request(socket, "pane.list", request_args) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    if !reply.ok {
        return fail(reply.text.trim_end());
    }
    let rows: Vec<Vec<&str>> = reply
        .text
        .lines()
        .map(|line| line.split('\t').collect::<Vec<&str>>())
        .filter(|f| f.len() == 15)
        .collect();
    let mut out = String::new();
    if parsed.has("--json") {
        let items: Vec<String> = rows
            .iter()
            .map(|f| {
                let number = |s: &str| s.parse::<u64>().unwrap_or(0);
                format!(
                    "{{\"pane\":{},\"session\":{},\"window\":{},\"window_name\":{},\"position\":{},\"x\":{},\"y\":{},\"cols\":{},\"rows\":{},\"title\":{},\"program\":{},\"focused\":{},\"window_shown\":{},\"dead\":{},\"exit_status\":{},\"popup\":{}}}",
                    number(f[0]),
                    json_text(f[1]),
                    number(f[2]),
                    json_text(f[3]),
                    number(f[4]),
                    number(f[5]),
                    number(f[6]),
                    number(f[7]),
                    number(f[8]),
                    json_text(f[9]),
                    json_text(f[10]),
                    f[11] == "1",
                    f[12] == "1",
                    !f[13].is_empty(),
                    f[13].parse::<i32>().map_or("null".to_string(), |c| c.to_string()),
                    f[14] == "1",
                )
            })
            .collect();
        out = format!("[{}]\n", items.join(","));
    } else {
        for f in rows {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}x{}\t{}\t{}\t{}\t{}\n",
                f[0],
                f[1],
                f[2],
                f[3],
                f[4],
                f[7],
                f[8],
                f[9],
                f[10],
                if f[11] == "1" { "*" } else { "" },
                [
                    match f[13] {
                        "" => String::new(),
                        code => format!("dead:{code}"),
                    },
                    if f[14] == "1" {
                        "popup".to_string()
                    } else {
                        String::new()
                    },
                ]
                .iter()
                .filter(|w| !w.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" "),
            ));
        }
    }
    emit(out.as_bytes());
    0
}

/// `arcade capture-pane [-t <pane>] [-p] [-S <line>] [-E <line>] [-J] [-N] [-e] [-a]`
pub fn capture_pane(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse_options(args, &["-p", "-J", "-N", "-e", "-a"], &["-t", "-S", "-E"]) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    if !parsed.rest.is_empty() {
        return usage("capture-pane takes no arguments besides its options");
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![format!("target={pane}")];
    if let Some(start) = parsed.value("-S") {
        request_args.push(format!("start={start}"));
    }
    if let Some(end) = parsed.value("-E") {
        request_args.push(format!("end={end}"));
    }
    let flags: String = ["J", "N", "e", "a"]
        .iter()
        .filter(|f| parsed.has(&format!("-{f}")))
        .copied()
        .collect();
    request_args.push(format!("flags={flags}"));
    let reply = match request(socket, "pane.capture", request_args) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    if !reply.ok {
        return fail(reply.text.trim_end());
    }
    emit(&reply.streamed);
    emit(reply.text.as_bytes());
    0
}

/// How much `--stdin` takes: a message to the daemon holds 8 MiB, and the daemon takes 4 MiB.
const STDIN_LIMIT: u64 = 4 * 1024 * 1024 + 1;

/// `arcade send-keys [-t <pane>] [-l] [-H] [-N <times>] [--paste] [--stdin] <key or text>...`
pub fn send_keys(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse_options(args, &["-l", "-H", "--paste", "--stdin"], &["-t", "-N"]) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    let modes: Vec<(&str, &str)> = [("-l", "literal"), ("-H", "hex"), ("--paste", "paste")]
        .into_iter()
        .filter(|(flag, _)| parsed.has(flag))
        .collect();
    if modes.len() > 1 {
        return usage("-l, -H and --paste cannot be used together");
    }
    let mode = modes.first().map_or("keys", |(_, mode)| mode);
    let count = match parsed.value("-N") {
        Some(n) => match n.parse::<usize>() {
            Ok(n) if n >= 1 => n,
            _ => return usage("-N needs a number of times, 1 or more"),
        },
        None => 1,
    };
    let mut words = parsed.rest.clone();
    if parsed.has("--stdin") {
        if mode != "literal" && mode != "paste" {
            return usage("--stdin goes with -l or --paste");
        }
        let mut text = Vec::new();
        if let Err(e) = std::io::Read::read_to_end(
            &mut std::io::Read::take(std::io::stdin().lock(), STDIN_LIMIT),
            &mut text,
        ) {
            return fail(&format!("cannot read the standard input: {e}"));
        }
        if text.len() as u64 >= STDIN_LIMIT {
            return fail("the standard input is too long: at most 4 MiB in a command");
        }
        match String::from_utf8(text) {
            Ok(text) => words.push(text),
            Err(_) => return fail("the standard input is not UTF-8 text"),
        }
    }
    if words.is_empty() {
        return usage("send-keys needs something to send");
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![
        format!("target={pane}"),
        format!("mode={mode}"),
        format!("count={count}"),
        "--".to_string(),
    ];
    request_args.extend(words);
    match request(socket, "pane.send-keys", request_args) {
        Ok(reply) if reply.ok => 0,
        Ok(reply) => fail(reply.text.trim_end()),
        Err(e) => fail(&e),
    }
}

/// Read the answers of a command that waits, until the last one. The text goes to the standard
/// output as it comes; the code is what the command ends with.
fn await_end(mut connection: Connection, say_ready: bool) -> u8 {
    loop {
        match connection.receive() {
            Ok(Some(ServerMessage::Output(bytes))) => match bytes.first() {
                Some(&READY) => {
                    if say_ready {
                        let mut err = std::io::stderr().lock();
                        let _ = err.write_all(b"ready\n");
                        let _ = err.flush();
                    }
                }
                // Nobody reads any more (a closed pipe): the command ends, and with it the
                // connection, which lets the daemon forget the wait.
                Some(&TEXT) if !emit(&bytes[1..]) => return 0,
                _ => {}
            },
            Ok(Some(ServerMessage::CommandResult { ok: true, .. })) => return 0,
            Ok(Some(ServerMessage::CommandResult { ok: false, output })) => {
                let (code, message) = match output.split_once('\t') {
                    Some((code, message)) => (code.parse().unwrap_or(EXIT_ERROR), message),
                    None => (EXIT_ERROR, output.as_str()),
                };
                let _ = writeln!(std::io::stderr(), "arcade: {}", message.trim_end());
                return code;
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "arcade: the daemon went away: the wait ended without its condition coming true"
                );
                return EXIT_DAEMON_GONE;
            }
        }
    }
}

/// Send a command that waits and read its answers.
fn wait_on(socket: &Path, name: &str, args: Vec<String>, say_ready: bool) -> u8 {
    let mut connection = match open(socket) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    if let Err(e) = connection.send(&ClientMessage::Command {
        name: name.to_string(),
        args,
    }) {
        return fail(&e);
    }
    await_end(connection, say_ready)
}

/// `arcade wait-for [-S | -L | -U] <channel>`
pub fn wait_for(socket: &Path, args: &[String]) -> u8 {
    let parsed = match parse_options(args, &["-S", "-L", "-U"], &[]) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    let [channel] = &parsed.rest[..] else {
        return usage("wait-for needs one channel name");
    };
    let name = match parsed.flags.as_slice() {
        [] => "waitfor.wait",
        [f] if f == "-S" => "waitfor.signal",
        [f] if f == "-L" => "waitfor.lock",
        [f] if f == "-U" => "waitfor.unlock",
        _ => return usage("-S, -L and -U cannot be used together"),
    };
    wait_on(socket, name, vec![channel.clone()], false)
}

/// A time as a number of milliseconds: `250ms`, `3s`, `1.5s`, `2m`, `1h`, `1d`; a bare number
/// is seconds.
pub fn parse_duration(text: &str) -> Result<u64, String> {
    let (number, unit) = match text.find(|c: char| c.is_ascii_alphabetic()) {
        Some(at) => text.split_at(at),
        None => (text, "s"),
    };
    let per_unit: f64 = match unit {
        "ms" => 1.0,
        "s" => 1000.0,
        "m" => 60_000.0,
        "h" => 3_600_000.0,
        "d" => 86_400_000.0,
        _ => {
            return Err(format!(
                "{text:?} is not a time: use 250ms, 3s, 2m, 1h or 1d"
            ));
        }
    };
    let value: f64 = number
        .parse()
        .map_err(|_| format!("{text:?} is not a time: use 250ms, 3s, 2m, 1h or 1d"))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!(
            "{text:?} is not a time: it must be more than nothing"
        ));
    }
    let ms = (value * per_unit).round();
    if ms > 7.0 * 86_400_000.0 {
        return Err(format!("{text:?} is too long: at most 7 days"));
    }
    Ok((ms as u64).max(1))
}

/// `arcade wait [-t <pane>] <condition> [--timeout <time>] [--follow] [--fresh] [--ready]`, with
/// one condition of `--output <regex>`, `--screen <regex>`, `--notify [<class>]`, `--idle <time>`
/// and `--exit`.
pub fn wait(socket: &Path, args: &[String]) -> u8 {
    // `--notify` may have a class after it or not: join it to the option so the parser sees one.
    let mut joined: Vec<String> = Vec::new();
    let mut words = args.iter().peekable();
    while let Some(word) = words.next() {
        if word == "--notify" {
            let class = words
                .next_if(|next| matches!(next.as_str(), "info" | "input" | "approval" | "error"))
                .cloned()
                .unwrap_or_default();
            joined.push(format!("--notify={class}"));
        } else {
            joined.push(word.clone());
        }
    }
    let parsed = match parse_options(
        &joined,
        &["--exit", "--follow", "--fresh", "--ready"],
        &[
            "-t",
            "--output",
            "--screen",
            "--notify",
            "--idle",
            "--timeout",
        ],
    ) {
        Ok(p) => p,
        Err(e) => return usage(&e),
    };
    if !parsed.rest.is_empty() {
        return usage("wait takes no arguments besides its options");
    }
    let mut conditions: Vec<(&str, String)> = Vec::new();
    for (option, cond) in [
        ("--output", "output"),
        ("--screen", "screen"),
        ("--notify", "notify"),
    ] {
        if let Some(value) = parsed.value(option) {
            conditions.push((cond, value.to_string()));
        }
    }
    if let Some(value) = parsed.value("--idle") {
        match parse_duration(value) {
            Ok(ms) => conditions.push(("idle", ms.to_string())),
            Err(e) => return usage(&format!("--idle: {e}")),
        }
    }
    if parsed.has("--exit") {
        conditions.push(("exit", String::new()));
    }
    let [(cond, arg)] = &conditions[..] else {
        return usage(
            "wait needs exactly one condition: --output, --screen, --notify, --idle or --exit",
        );
    };
    if parsed.has("--follow") && !matches!(*cond, "output" | "notify") {
        return usage("--follow goes with --output or --notify");
    }
    if parsed.has("--fresh") && *cond != "screen" {
        return usage("--fresh goes with --screen");
    }
    let pane = match target(socket, parsed.value("-t")) {
        Ok(p) => p,
        Err(e) => return fail(&e),
    };
    let mut request_args = vec![
        format!("target={pane}"),
        format!("cond={cond}"),
        format!("arg={arg}"),
    ];
    if let Some(timeout) = parsed.value("--timeout") {
        match parse_duration(timeout) {
            Ok(ms) => request_args.push(format!("timeout={ms}")),
            Err(e) => return usage(&format!("--timeout: {e}")),
        }
    }
    if parsed.has("--follow") {
        request_args.push("follow=1".to_string());
    }
    if parsed.has("--fresh") {
        request_args.push("fresh=1".to_string());
    }
    wait_on(socket, "wait.pane", request_args, parsed.has("--ready"))
}
