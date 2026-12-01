//! Kitty graphics commands (`ESC _ G ... ESC \`) the program writes: the library keeps no images
//! here, so a pane that asks for them gets each command whole as an event, to be passed on. The
//! placeholder cells that show a virtual image are ordinary text with a colour, and stay so.

use arcade_term::{Color, Event, Term, TermConfig};

fn term(graphics: bool) -> Term {
    let mut t = Term::new(TermConfig::new(20, 4)).unwrap();
    t.set_graphics(graphics);
    t
}

fn commands(t: &mut Term) -> Vec<Vec<u8>> {
    t.drain_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Graphics(b) => Some(b),
            _ => None,
        })
        .collect()
}

const SEND: &[u8] = b"Gi=7,a=T,U=1,f=24,s=1,v=1,q=2;AAAA";

fn wrapped(body: &[u8]) -> Vec<u8> {
    let mut v = b"hi\x1b_".to_vec();
    v.extend_from_slice(body);
    v.extend_from_slice(b"\x1b\\there");
    v
}

#[test]
fn a_command_comes_out_whole_and_the_text_around_it_stays() {
    let mut t = term(true);
    t.feed(&wrapped(SEND));
    assert_eq!(commands(&mut t), vec![SEND.to_vec()]);
    assert_eq!(t.row_text(0), "hithere");
}

#[test]
fn nothing_comes_out_unless_asked() {
    let mut t = term(false);
    t.feed(&wrapped(SEND));
    assert!(commands(&mut t).is_empty());
    assert_eq!(t.row_text(0), "hithere");
}

#[test]
fn a_command_cut_at_any_byte_comes_out_once_and_whole() {
    let input = wrapped(SEND);
    for cut in 1..input.len() {
        let mut t = term(true);
        t.feed(&input[..cut]);
        t.feed(&input[cut..]);
        assert_eq!(commands(&mut t), vec![SEND.to_vec()], "cut at {cut}");
        assert_eq!(t.row_text(0), "hithere", "cut at {cut}");
    }
}

#[test]
fn a_command_fed_a_byte_at_a_time_comes_out_once_and_whole() {
    let mut t = term(true);
    for b in wrapped(SEND) {
        t.feed(&[b]);
    }
    assert_eq!(commands(&mut t), vec![SEND.to_vec()]);
}

#[test]
fn two_commands_in_one_write_come_out_in_order() {
    let mut t = term(true);
    let mut input = wrapped(b"Gi=1,m=1;AAAA");
    input.extend_from_slice(&wrapped(b"Gm=0;BBBB"));
    t.feed(&input);
    assert_eq!(
        commands(&mut t),
        vec![b"Gi=1,m=1;AAAA".to_vec(), b"Gm=0;BBBB".to_vec()]
    );
}

#[test]
fn the_terminator_may_be_the_eight_bit_one() {
    let mut t = term(true);
    let mut input = b"\x1b_".to_vec();
    input.extend_from_slice(SEND);
    input.push(0x9c);
    t.feed(&input);
    assert_eq!(commands(&mut t), vec![SEND.to_vec()]);
}

#[test]
fn a_cancelled_command_comes_out_never() {
    let mut t = term(true);
    let mut input = b"\x1b_".to_vec();
    input.extend_from_slice(SEND);
    input.push(0x18);
    input.extend_from_slice(b"ok");
    t.feed(&input);
    assert!(commands(&mut t).is_empty());
    assert_eq!(t.row_text(0), "ok");
}

#[test]
fn other_strings_are_not_graphics() {
    let mut t = term(true);
    t.feed(b"\x1b_Xhello\x1b\\\x1b^pm\x1b\\\x1bXsos\x1b\\\x1b]0;title\x07ok");
    assert!(commands(&mut t).is_empty());
    assert_eq!(t.row_text(0), "ok");
}

#[test]
fn a_command_too_long_is_dropped_whole_and_the_next_one_still_comes() {
    let mut t = term(true);
    let mut big = b"\x1b_Gi=1;".to_vec();
    big.resize(big.len() + 2 * 1024 * 1024, b'A');
    big.extend_from_slice(b"\x1b\\");
    t.feed(&big);
    t.feed(&wrapped(SEND));
    assert_eq!(commands(&mut t), vec![SEND.to_vec()]);
}

#[test]
fn a_query_is_answered_by_the_library_as_it_always_was_and_is_reported_too() {
    let mut t = term(true);
    let query = b"Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA";
    let mut input = b"\x1b_".to_vec();
    input.extend_from_slice(query);
    input.extend_from_slice(b"\x1b\\");
    t.feed(&input);
    let events = t.drain_events();
    assert!(events.contains(&Event::Reply(b"\x1b_Gi=31;OK\x1b\\".to_vec())));
    assert!(events.contains(&Event::Graphics(query.to_vec())));
}

#[test]
fn a_placeholder_cell_keeps_its_marks_and_the_colour_that_names_the_image() {
    let mut t = term(true);
    t.feed(
        "\x1b[38;2;0;0;7m\u{10EEEE}\u{0305}\u{030D}\u{10EEEE}\u{0305}\u{030E}\x1b[0m!".as_bytes(),
    );
    let screen = t.screen().unwrap();
    assert_eq!(screen[0][0].text, "\u{10EEEE}\u{0305}\u{030D}");
    assert_eq!(screen[0][1].text, "\u{10EEEE}\u{0305}\u{030E}");
    assert_eq!(screen[0][2].text, "!");
    assert_eq!(t.style_at(0, 0).fg, Color::Rgb(0, 0, 7));
    assert_eq!(t.style_at(0, 1).fg, Color::Rgb(0, 0, 7));
}

/// What the library does with a program that wraps a command for tmux (`ESC P tmux; ... ESC \`,
/// each ESC inside doubled): the doubled ESC ends the string and starts the next, so the command
/// inside is read as a plain one. Nothing else of the wrapper reaches the screen.
#[test]
fn a_command_wrapped_for_tmux_is_read_as_a_plain_one() {
    let mut t = term(true);
    t.feed(b"\x1bPtmux;\x1b\x1b_Gi=1,a=t;AAAA\x1b\x1b\\\x1b\\ok");
    assert_eq!(commands(&mut t), vec![b"Gi=1,a=t;AAAA".to_vec()]);
    assert_eq!(t.row_text(0), "ok");
}

#[test]
fn a_string_for_tmux_that_is_no_graphics_draws_nothing_and_reports_nothing() {
    let mut t = term(true);
    t.feed(b"\x1bPtmux;\x1b\x1b]52;c;aGk=\x07\x1b\\ok");
    assert!(commands(&mut t).is_empty());
    assert_eq!(t.row_text(0), "ok");
}
