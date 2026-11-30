//! The numbers `display-panes` draws over the panes: one large character in the middle of each
//! pane, and the key that goes to the pane it stands on.
//!
//! The first ten panes of a window are `0` to `9` and the next ones `a` to `z`, in the order
//! `arcade list-panes` gives their positions. A character is a block of cells five rows high and
//! six columns wide (each dot of a three by five face is two cells, since a cell is about twice
//! as high as it is wide); a pane too small for that gets the character alone.

use arcade_term::Cell;

use crate::compose::text_cells;
use crate::layout::Rect;
use crate::theme::{self, Role};

/// The most panes that can be numbered: ten digits and twenty-six letters.
#[cfg(test)]
const MAX: usize = 36;

/// The character that stands for the pane at `position` (counted from 0).
pub fn label_of(position: usize) -> Option<char> {
    match position {
        0..=9 => char::from_digit(position as u32, 10),
        10..=35 => char::from_u32('a' as u32 + position as u32 - 10),
        _ => None,
    }
}

/// The position a typed character stands for, in either case.
pub fn position_of(c: char) -> Option<usize> {
    match c.to_ascii_lowercase() {
        d @ '0'..='9' => Some(d as usize - '0' as usize),
        l @ 'a'..='z' => Some(l as usize - 'a' as usize + 10),
        _ => None,
    }
}

/// The face of a character: five rows of three dots, `#` for a dot that is drawn.
fn face(c: char) -> Option<[&'static str; 5]> {
    Some(match c {
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", "###", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "###", "..#", "###"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", "..#", "..#"],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        'a' => [".#.", "#.#", "###", "#.#", "#.#"],
        'b' => ["##.", "#.#", "##.", "#.#", "##."],
        'c' => ["###", "#..", "#..", "#..", "###"],
        'd' => ["##.", "#.#", "#.#", "#.#", "##."],
        'e' => ["###", "#..", "##.", "#..", "###"],
        'f' => ["###", "#..", "##.", "#..", "#.."],
        'g' => ["###", "#..", "#.#", "#.#", "###"],
        'h' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'i' => ["###", ".#.", ".#.", ".#.", "###"],
        'j' => ["..#", "..#", "..#", "#.#", "###"],
        'k' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'l' => ["#..", "#..", "#..", "#..", "###"],
        'm' => ["#.#", "###", "###", "#.#", "#.#"],
        'n' => ["##.", "#.#", "#.#", "#.#", "#.#"],
        'o' => [".#.", "#.#", "#.#", "#.#", ".#."],
        'p' => ["###", "#.#", "###", "#..", "#.."],
        'q' => [".#.", "#.#", "#.#", "###", "..#"],
        'r' => ["###", "#.#", "##.", "#.#", "#.#"],
        's' => [".##", "#..", ".#.", "..#", "##."],
        't' => ["###", ".#.", ".#.", ".#.", ".#."],
        'u' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'v' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'w' => ["#.#", "#.#", "###", "###", "#.#"],
        'x' => ["#.#", "#.#", ".#.", "#.#", "#.#"],
        'y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        'z' => ["###", "..#", ".#.", "#..", "###"],
        _ => return None,
    })
}

/// The width and height, in cells, of a large character.
pub const FACE_CELLS: (u16, u16) = (6, 5);

/// A piece of one row to lay over the screen: where it starts, and its cells.
pub type Strip = (u16, u16, Vec<Cell>);

/// What to lay over the pane in `rect` for the character `c`: the dots of a large face in the
/// middle when the pane has room for one (what is under the dots that are not drawn stays), else
/// the character alone on a block of three cells. Nothing when the pane has no room at all.
pub fn draw(rect: Rect, c: char, focus: bool) -> Vec<Strip> {
    let style = theme::style(if focus {
        Role::PaneNumberFocus
    } else {
        Role::PaneNumber
    });
    if rect.w == 0 || rect.h == 0 {
        return Vec::new();
    }
    let Some(face) = face(c).filter(|_| rect.w >= FACE_CELLS.0 && rect.h >= FACE_CELLS.1) else {
        let width = rect.w.min(3);
        let text = format!("{c:^w$}", w = usize::from(width));
        return vec![(
            rect.x + (rect.w - width) / 2,
            rect.y + rect.h / 2,
            text_cells(&text, style),
        )];
    };
    let x = rect.x + (rect.w - FACE_CELLS.0) / 2;
    let y = rect.y + (rect.h - FACE_CELLS.1) / 2;
    let mut strips = Vec::new();
    for (row, dots) in face.iter().enumerate() {
        let mut run_from: Option<usize> = None;
        for (dot, shown) in dots
            .chars()
            .map(|d| d == '#')
            .chain(std::iter::once(false))
            .enumerate()
        {
            match (shown, run_from) {
                (true, None) => run_from = Some(dot),
                (false, Some(from)) => {
                    strips.push((
                        x + (from as u16) * 2,
                        y + row as u16,
                        text_cells(&"  ".repeat(dot - from), style),
                    ));
                    run_from = None;
                }
                _ => {}
            }
        }
    }
    strips
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(strips: &[Strip]) -> Vec<(u16, u16, usize)> {
        strips.iter().map(|(x, y, c)| (*x, *y, c.len())).collect()
    }

    #[test]
    fn the_first_ten_panes_are_digits_and_the_rest_letters_and_a_typed_key_finds_its_pane() {
        assert_eq!(label_of(0), Some('0'));
        assert_eq!(label_of(9), Some('9'));
        assert_eq!(label_of(10), Some('a'));
        assert_eq!(label_of(35), Some('z'));
        assert_eq!(label_of(36), None);
        for position in 0..MAX {
            let c = label_of(position).unwrap();
            assert_eq!(position_of(c), Some(position), "{c}");
            assert_eq!(position_of(c.to_ascii_uppercase()), Some(position), "{c}");
        }
        assert_eq!(position_of('-'), None);
        assert_eq!(position_of('é'), None);
    }

    #[test]
    fn every_character_has_a_face_of_five_rows_and_three_dots() {
        for position in 0..MAX {
            let c = label_of(position).unwrap();
            let face = face(c).unwrap_or_else(|| panic!("no face for {c}"));
            for row in face {
                assert_eq!(row.len(), 3, "{c}");
                assert!(row.chars().all(|d| d == '#' || d == '.'), "{c}");
            }
            assert!(face.iter().any(|r| r.contains('#')), "{c}");
        }
        // No two characters look alike.
        let mut seen = std::collections::HashSet::new();
        for position in 0..MAX {
            assert!(seen.insert(face(label_of(position).unwrap())), "{position}");
        }
    }

    #[test]
    fn a_large_face_is_in_the_middle_of_a_pane_and_leaves_the_empty_dots_alone() {
        // A one is `.#.` / `##.` / `.#.` / `.#.` / `###`: runs of cells row by row.
        let strips = draw(Rect::new(10, 4, 20, 9), '1', false);
        assert_eq!(
            text_of(&strips),
            [
                (10 + 7 + 2, 4 + 2, 2),
                (10 + 7, 4 + 3, 4),
                (10 + 7 + 2, 4 + 4, 2),
                (10 + 7 + 2, 4 + 5, 2),
                (10 + 7, 4 + 6, 6),
            ]
        );
        let focus = draw(Rect::new(10, 4, 20, 9), '1', true);
        assert_ne!(strips[0].2[0].style, focus[0].2[0].style);
    }

    #[test]
    fn a_small_pane_gets_the_character_alone_and_a_pane_with_no_room_gets_nothing() {
        let strips = draw(Rect::new(0, 0, 5, 3), 'a', false);
        assert_eq!(strips.len(), 1);
        let (x, y, cells) = &strips[0];
        assert_eq!((*x, *y, cells.len()), (1, 1, 3));
        assert_eq!(cells[1].text, "a");
        let narrow = draw(Rect::new(7, 2, 1, 1), '3', true);
        assert_eq!(narrow.len(), 1);
        assert_eq!(narrow[0].2[0].text, "3");
        assert!(draw(Rect::new(0, 0, 0, 4), '3', false).is_empty());
        assert!(draw(Rect::new(0, 0, 4, 0), '3', false).is_empty());
    }
}
