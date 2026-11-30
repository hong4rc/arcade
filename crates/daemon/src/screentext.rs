//! The text of a pane's screen and scrollback, for `arcade capture-pane` and `arcade wait
//! --screen`. It is read from the terminal state the daemon keeps, never from a frame that was
//! drawn, so a pane that nobody looks at reads the same as one that is shown.

use arcade_term::{Cell, CellWidth, Color, Style, Term, Underline};

/// One end of the range of lines to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// `-`: the start of the scrollback for the first line, the end of the screen for the last.
    Boundary,
    /// A line counted as `tmux capture-pane` counts: 0 is the first line of the screen, negative
    /// numbers go into the scrollback.
    Line(i64),
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub start: Edge,
    pub end: Edge,
    /// `-J`: join the lines the terminal wrapped into one, keeping the trailing spaces.
    pub join: bool,
    /// `-N`: keep the spaces a program wrote at the end of a line.
    pub keep_trailing: bool,
    /// `-e`: write the colours and the style as escape sequences.
    pub styled: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            start: Edge::Line(0),
            end: Edge::Boundary,
            join: false,
            keep_trailing: false,
            styled: false,
        }
    }
}

/// Read a `-S` or `-E` value.
pub fn parse_edge(text: &str) -> Result<Edge, String> {
    if text == "-" {
        return Ok(Edge::Boundary);
    }
    text.parse::<i64>()
        .map(Edge::Line)
        .map_err(|_| format!("not a line number: {text:?}"))
}

/// Whether a cell takes part in the line when it is cut after its last cell: it holds text (a
/// space the program wrote counts when `keep` is set), or has a background colour of its own.
fn counts(cell: &Cell, keep: bool) -> bool {
    if cell.style.bg != Color::Default {
        return true;
    }
    if keep {
        !cell.text.is_empty()
    } else {
        cell.text.chars().any(|c| c != ' ')
    }
}

/// The number of cells of a row that are kept: up to and including the last one that counts.
fn kept(cells: &[Cell], keep: bool) -> usize {
    cells
        .iter()
        .rposition(|c| counts(c, keep))
        .map_or(0, |i| i + 1)
}

fn push_color(params: &mut Vec<String>, color: Color, base: u8, extended: u8) {
    match color {
        Color::Default => {}
        Color::Indexed(n) if n < 8 => params.push((base + n).to_string()),
        Color::Indexed(n) if n < 16 => params.push((base + 60 + (n - 8)).to_string()),
        Color::Indexed(n) => params.push(format!("{extended};5;{n}")),
        Color::Rgb(r, g, b) => params.push(format!("{extended};2;{r};{g};{b}")),
    }
}

/// The escape sequence that gives the style, starting from nothing.
fn style_sequence(style: &Style) -> String {
    if *style == Style::default() {
        return "\x1b[0m".to_string();
    }
    let mut params: Vec<String> = vec!["0".to_string()];
    for (on, code) in [
        (style.bold, "1"),
        (style.faint, "2"),
        (style.italic, "3"),
        (style.blink, "5"),
        (style.inverse, "7"),
        (style.invisible, "8"),
        (style.strike, "9"),
        (style.overline, "53"),
    ] {
        if on {
            params.push(code.to_string());
        }
    }
    match style.underline {
        Underline::None => {}
        Underline::Single => params.push("4".to_string()),
        Underline::Double => params.push("21".to_string()),
        Underline::Curly => params.push("4:3".to_string()),
        Underline::Dotted => params.push("4:4".to_string()),
        Underline::Dashed => params.push("4:5".to_string()),
    }
    push_color(&mut params, style.fg, 30, 38);
    push_color(&mut params, style.bg, 40, 48);
    push_color(&mut params, style.underline_color, 0, 58);
    format!("\x1b[{}m", params.join(";"))
}

/// Write the first `end` cells of a row. A cell that is empty is a space; the second column of a
/// wide character is skipped.
fn write_cells(out: &mut String, cells: &[Cell], styled: bool, style: &mut Style) {
    for cell in cells {
        if cell.width == CellWidth::SpacerTail {
            continue;
        }
        if styled && cell.style != *style {
            out.push_str(&style_sequence(&cell.style));
            *style = cell.style;
        }
        if cell.text.is_empty() {
            out.push(' ');
        } else {
            out.push_str(&cell.text);
        }
    }
}

/// Whether a row shows nothing: no text and no background colour.
fn blank(cells: &[Cell]) -> bool {
    cells.iter().all(|c| !counts(c, false))
}

/// The lines of `term` that the options ask for, each ending in a newline. Trailing empty lines
/// are left out when the range reaches the end of the screen.
pub fn capture(term: &Term, options: &Options) -> String {
    let history = i64::try_from(term.scrollback_lines()).unwrap_or(0);
    let rows = i64::from(term.rows());
    let last_line = rows - 1;
    let resolve = |edge: Edge, boundary: i64| match edge {
        Edge::Boundary => boundary,
        Edge::Line(n) => n,
    };
    let mut first = resolve(options.start, -history).clamp(-history, last_line);
    let mut last = resolve(options.end, last_line).clamp(-history, last_line);
    if first > last {
        std::mem::swap(&mut first, &mut last);
    }
    // Rows are counted from the oldest scrollback line.
    let to_row = |line: i64| usize::try_from(line + history).unwrap_or(0);
    let (first_row, last_row) = (to_row(first), to_row(last));

    struct Logical {
        text: String,
        blank: bool,
    }
    let mut lines: Vec<Logical> = Vec::new();
    let mut row = first_row;
    while row <= last_row {
        let Some(line) = term.line(row) else {
            break;
        };
        let mut text = String::new();
        let mut style = Style::default();
        let mut is_blank = blank(&line.cells);
        let mut current = line;
        loop {
            let next = if options.join && row < last_row {
                term.line(row + 1).filter(|n| n.continues)
            } else {
                None
            };
            let cells = &current.cells;
            let end = if next.is_some() {
                // A row the terminal wrapped is full: only the padding left by a wide character
                // that did not fit is cut.
                kept(cells, true)
            } else {
                kept(cells, options.keep_trailing || options.join)
            };
            write_cells(&mut text, &cells[..end], options.styled, &mut style);
            match next {
                Some(next) => {
                    row += 1;
                    is_blank &= blank(&next.cells);
                    current = next;
                }
                None => break,
            }
        }
        if options.styled && style != Style::default() {
            text.push_str("\x1b[0m");
        }
        lines.push(Logical {
            text,
            blank: is_blank,
        });
        row += 1;
    }
    if last == last_line {
        while lines.last().is_some_and(|l| l.blank) {
            lines.pop();
        }
    }
    let mut out = String::new();
    for line in lines {
        out.push_str(&line.text);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_term::TermConfig;

    fn term(cols: u16, rows: u16, bytes: &str) -> Term {
        let mut t = Term::new(TermConfig::new(cols, rows)).unwrap();
        t.feed(bytes.as_bytes());
        t
    }

    #[test]
    fn the_screen_is_read_line_by_line_without_trailing_blanks_or_empty_lines() {
        let t = term(20, 6, "ab  \r\ncd\r\n\r\nef");
        assert_eq!(capture(&t, &Options::default()), "ab\ncd\n\nef\n");
    }

    #[test]
    fn wide_characters_combining_marks_and_emoji_come_out_once() {
        let t = term(20, 4, "日本語 x\r\ne\u{301}a\r\n👍 ok");
        assert_eq!(
            capture(&t, &Options::default()),
            "日本語 x\ne\u{301}a\n👍 ok\n"
        );
    }

    #[test]
    fn ranges_count_from_the_first_line_of_the_screen_and_go_into_the_scrollback() {
        let mut text = String::new();
        for n in 0..10 {
            text.push_str(&format!("line{n}\r\n"));
        }
        let t = term(20, 4, &text);
        // The screen shows line7, line8, line9 and an empty line; line0..line6 are history.
        assert_eq!(t.scrollback_lines(), 7);
        let all = capture(
            &t,
            &Options {
                start: Edge::Boundary,
                ..Options::default()
            },
        );
        assert_eq!(all.lines().count(), 10);
        assert!(all.starts_with("line0\n") && all.ends_with("line9\n"));
        let some = capture(
            &t,
            &Options {
                start: Edge::Line(-5),
                end: Edge::Line(-1),
                ..Options::default()
            },
        );
        assert_eq!(some, "line2\nline3\nline4\nline5\nline6\n");
        // Past the ends is cut to the ends; a start after the end swaps them.
        let clamped = capture(
            &t,
            &Options {
                start: Edge::Line(-100),
                end: Edge::Line(-6),
                ..Options::default()
            },
        );
        assert_eq!(clamped, "line0\nline1\n");
        let swapped = capture(
            &t,
            &Options {
                start: Edge::Line(-1),
                end: Edge::Line(-2),
                ..Options::default()
            },
        );
        assert_eq!(swapped, "line5\nline6\n");
        // The empty lines at the end of the screen go; those inside a range stay.
        let to_the_end = capture(
            &t,
            &Options {
                start: Edge::Line(2),
                end: Edge::Line(3),
                ..Options::default()
            },
        );
        assert_eq!(to_the_end, "line9\n");
        let gaps = term(20, 4, "a\r\n\r\nb");
        let inside = capture(
            &gaps,
            &Options {
                start: Edge::Line(0),
                end: Edge::Line(1),
                ..Options::default()
            },
        );
        assert_eq!(inside, "a\n\n");
    }

    #[test]
    fn wrapped_lines_are_joined_only_when_asked() {
        let t = term(10, 4, "0123456789abc\r\nnext");
        assert_eq!(capture(&t, &Options::default()), "0123456789\nabc\nnext\n");
        let joined = capture(
            &t,
            &Options {
                join: true,
                ..Options::default()
            },
        );
        assert_eq!(joined, "0123456789abc\nnext\n");
    }

    #[test]
    fn trailing_spaces_stay_only_when_asked_and_only_those_the_program_wrote() {
        let t = term(10, 3, "ab  \r\ncd");
        let kept = capture(
            &t,
            &Options {
                keep_trailing: true,
                ..Options::default()
            },
        );
        assert_eq!(kept, "ab  \ncd\n");
    }

    #[test]
    fn colours_and_styles_are_written_as_escape_sequences_when_asked() {
        let t = term(
            20,
            3,
            "\x1b[31mred\x1b[0m plain\r\n\x1b[1;38;5;200mhot\x1b[0m",
        );
        let styled = capture(
            &t,
            &Options {
                styled: true,
                ..Options::default()
            },
        );
        assert_eq!(
            styled,
            "\x1b[0;31mred\x1b[0m plain\n\x1b[0;1;38;5;200mhot\x1b[0m\n"
        );
        let plain = capture(&t, &Options::default());
        assert_eq!(plain, "red plain\nhot\n");
    }

    #[test]
    fn edges_are_read_as_tmux_reads_them() {
        assert_eq!(parse_edge("-"), Ok(Edge::Boundary));
        assert_eq!(parse_edge("-5"), Ok(Edge::Line(-5)));
        assert_eq!(parse_edge("0"), Ok(Edge::Line(0)));
        assert!(parse_edge("x").is_err());
    }
}
