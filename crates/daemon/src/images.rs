//! Images that a pane's program draws with the kitty graphics protocol, passed to the host
//! terminal (`[terminal] allow-images`).
//!
//! Only the form that lives inside the pane is passed: an image sent with a virtual placement
//! (`U=1`), which the host draws where cells hold the placeholder character U+10EEEE. Those are
//! ordinary cells of the pane's screen, so they are cut to the pane, drawn only while the pane
//! is on screen, and gone with the window, like any other text. A placement at the host's
//! cursor, a deletion by position, a query and an animation all depend on where the host's
//! cursor or screen is, which is Arcade's and not the pane's, so they are dropped.
//!
//! Everything passed is rebuilt from checked pieces, never copied through: keys and values of
//! the control part are letters, digits and `-`, the data is base64, and `q=2` is always added
//! so the host never answers (its answer would arrive as keys typed into some pane).

use std::collections::{BTreeSet, HashMap};

/// How many different images one pane may have at the host at a time.
pub const IMAGES_PER_PANE: usize = 64;

/// Keys of the control part that are written to the host for each action; every other key is
/// left out, so nothing the host would read as a file, a position or another image is written.
const TRANSMIT_KEYS: &[&str] = &[
    "a", "f", "s", "v", "i", "m", "o", "U", "c", "r", "p", "C", "z",
];
const PLACE_KEYS: &[&str] = &["a", "i", "p", "U", "c", "r", "C", "z"];
const DELETE_KEYS: &[&str] = &["a", "d", "i", "p"];

/// How many bytes of a transfer in pieces one pane may have waiting for its last piece.
///
/// The host terminal has a single unfinished transfer per screen, and takes every transfer
/// command that comes while one is open as its next piece, so two panes sending pieces in turn
/// would spoil each other's image. The pieces are kept here and written in one block when the
/// last one comes; a pane that goes past this loses the whole transfer.
pub const HELD_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Debug, Default)]
enum Chunks {
    #[default]
    None,
    /// The commands of a transfer so far, written to the host when its last piece comes.
    Hold(Vec<u8>),
    /// The transfer was dropped, so its next pieces are too.
    Drop,
}

/// The image numbers are one space for the whole host terminal, whatever pane sends them: which
/// pane has each one.
#[derive(Debug, Default)]
pub struct Owners(HashMap<u32, u64>);

impl Owners {
    /// Whether `pane` has the number now: it is free, or it already had it.
    fn claim(&mut self, id: u32, pane: u64) -> bool {
        *self.0.entry(id).or_insert(pane) == pane
    }

    fn release(&mut self, id: u32, pane: u64) {
        if self.0.get(&id) == Some(&pane) {
            self.0.remove(&id);
        }
    }
}

/// What a pane has put at the host: the image numbers it sent that are still there.
#[derive(Debug, Default)]
pub struct PaneImages {
    ids: BTreeSet<u32>,
    chunks: Chunks,
    /// The client whose terminal was sent them, to take them back from it.
    pub client: Option<u64>,
}

fn host_command(control: &str, payload: &str) -> Vec<u8> {
    let mut out = format!("\x1b_G{control}");
    if !payload.is_empty() {
        out.push(';');
        out.push_str(payload);
    }
    out.push_str("\x1b\\");
    out.into_bytes()
}

fn delete_one(id: u32) -> Vec<u8> {
    host_command(&format!("a=d,d=I,i={id},q=2"), "")
}

struct Command<'a> {
    keys: Vec<(&'a str, &'a str)>,
    payload: &'a str,
}

impl<'a> Command<'a> {
    fn parse(apc: &'a [u8]) -> Option<Command<'a>> {
        let text = std::str::from_utf8(apc).ok()?.strip_prefix('G')?;
        let (control, payload) = text.split_once(';').unwrap_or((text, ""));
        let valid_value = |v: &str| v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let mut keys = Vec::new();
        for part in control.split(',').filter(|p| !p.is_empty()) {
            let (k, v) = part.split_once('=')?;
            if k.len() != 1 || !k.bytes().all(|b| b.is_ascii_alphabetic()) || !valid_value(v) {
                return None;
            }
            // The host keeps the last of a repeated key and a check here would see the first.
            if keys.iter().any(|(seen, _)| *seen == k) {
                return None;
            }
            keys.push((k, v));
        }
        if !payload
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        {
            return None;
        }
        Some(Command { keys, payload })
    }

    fn get(&self, key: &str) -> Option<&'a str> {
        self.keys.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    fn id(&self) -> Option<u32> {
        self.get("i")?.parse().ok().filter(|n| *n != 0)
    }

    fn more(&self) -> bool {
        self.get("m") == Some("1")
    }

    /// The command for the host: the keys of `allowed` it has, then `q=2`.
    fn for_host(&self, allowed: &[&str]) -> Vec<u8> {
        let mut control: Vec<String> = self
            .keys
            .iter()
            .filter(|(k, _)| allowed.contains(k))
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        control.push("q=2".to_string());
        host_command(&control.join(","), self.payload)
    }
}

impl PaneImages {
    /// Take one command of the program (`G...`, without `ESC _` and the terminator). What comes
    /// back is what to write to the host terminal: nothing when the command is not passed on.
    pub fn command(&mut self, pane: u64, owners: &mut Owners, apc: &[u8]) -> Vec<u8> {
        let Some(cmd) = Command::parse(apc) else {
            // Not a command we can vouch for; what it was in the middle of is lost with it.
            self.chunks = Chunks::None;
            return Vec::new();
        };
        let continuation = !matches!(self.chunks, Chunks::None)
            && cmd.get("a").is_none()
            && cmd.get("i").is_none();
        if continuation {
            // A piece is only `m` and data: any other key makes the host drop the unfinished load
            // and read the piece as a new transfer, which could name a file.
            let plain = cmd.keys.iter().all(|(k, _)| matches!(*k, "m" | "q"));
            if !plain {
                self.chunks = if cmd.more() {
                    Chunks::Drop
                } else {
                    Chunks::None
                };
                return Vec::new();
            }
            let Chunks::Hold(mut held) = std::mem::take(&mut self.chunks) else {
                if cmd.more() {
                    self.chunks = Chunks::Drop;
                }
                return Vec::new();
            };
            held.extend(cmd.for_host(&["m"]));
            if !cmd.more() {
                return held;
            }
            self.chunks = if held.len() > HELD_LIMIT {
                Chunks::Drop
            } else {
                Chunks::Hold(held)
            };
            return Vec::new();
        }
        self.chunks = Chunks::None;
        match cmd.get("a").unwrap_or("t") {
            action @ ("t" | "T") => {
                let allowed = cmd.get("I").is_none()
                    && matches!(cmd.get("t"), None | Some("d"))
                    && (action == "t" || cmd.get("U") == Some("1"));
                let Some(id) = cmd.id().filter(|_| allowed) else {
                    self.chunks = if cmd.more() {
                        Chunks::Drop
                    } else {
                        Chunks::None
                    };
                    return Vec::new();
                };
                let full = self.ids.len() >= IMAGES_PER_PANE && !self.ids.contains(&id);
                if full || !owners.claim(id, pane) {
                    self.chunks = if cmd.more() {
                        Chunks::Drop
                    } else {
                        Chunks::None
                    };
                    return Vec::new();
                }
                self.ids.insert(id);
                let first = cmd.for_host(TRANSMIT_KEYS);
                if cmd.more() {
                    self.chunks = Chunks::Hold(first);
                    return Vec::new();
                }
                first
            }
            "p" => match cmd.id() {
                Some(id)
                    if self.ids.contains(&id)
                        && cmd.get("U") == Some("1")
                        && cmd.get("I").is_none() =>
                {
                    cmd.for_host(PLACE_KEYS)
                }
                _ => Vec::new(),
            },
            "d" => match cmd.get("d").unwrap_or("a") {
                "a" | "A" => self.take_all(pane, owners),
                which @ ("i" | "I") => match cmd.id() {
                    Some(id) if self.ids.contains(&id) => {
                        if which == "I" {
                            self.ids.remove(&id);
                            owners.release(id, pane);
                        }
                        cmd.for_host(DELETE_KEYS)
                    }
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Deletions for every image this pane has at the host, and forget them.
    pub fn take_all(&mut self, pane: u64, owners: &mut Owners) -> Vec<u8> {
        self.chunks = Chunks::None;
        std::mem::take(&mut self.ids)
            .into_iter()
            .flat_map(|id| {
                owners.release(id, pane);
                delete_one(id)
            })
            .collect()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

#[cfg(test)]
thread_local! {
    static OWNERS: std::cell::RefCell<Owners> = std::cell::RefCell::new(Owners::default());
}

/// The command of pane 1, with the table of owners of this test.
#[cfg(test)]
fn pass(p: &mut PaneImages, apc: &str) -> String {
    pass_as(p, 1, apc)
}

#[cfg(test)]
fn pass_as(p: &mut PaneImages, pane: u64, apc: &str) -> String {
    OWNERS
        .with(|o| String::from_utf8(p.command(pane, &mut o.borrow_mut(), apc.as_bytes())).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_virtual_image_is_passed_with_the_host_told_not_to_answer() {
        let mut p = PaneImages::default();
        assert_eq!(
            pass(&mut p, "Gi=7,a=T,U=1,f=24,s=1,v=1,q=1;AAAA"),
            "\x1b_Gi=7,a=T,U=1,f=24,s=1,v=1,q=2;AAAA\x1b\\"
        );
        assert_eq!(
            pass(&mut p, "Gi=8,a=t,f=100"),
            "\x1b_Gi=8,a=t,f=100,q=2\x1b\\"
        );
        assert!(!p.is_empty());
    }

    #[test]
    fn a_display_at_the_cursor_is_dropped() {
        let mut p = PaneImages::default();
        assert_eq!(pass(&mut p, "Gi=7,a=T,f=24,s=1,v=1;AAAA"), "");
        assert_eq!(pass(&mut p, "Gi=7,a=T,U=0;AAAA"), "");
        assert!(p.is_empty());
    }

    #[test]
    fn a_transfer_in_pieces_goes_whole_or_not_at_all() {
        let mut p = PaneImages::default();
        assert_eq!(pass(&mut p, "Gi=1,a=T,U=1,m=1;AAAA"), "");
        assert_eq!(pass(&mut p, "Gm=1;BBBB"), "");
        assert_eq!(
            pass(&mut p, "Gm=0;CCCC"),
            "\x1b_Gi=1,a=T,U=1,m=1,q=2;AAAA\x1b\\\x1b_Gm=1,q=2;BBBB\x1b\\\x1b_Gm=0,q=2;CCCC\x1b\\"
        );
        // Done: a piece with no command in front of it is nothing now? It is a command of its
        // own with the default action, and has no image number.
        assert_eq!(pass(&mut p, "Gm=0;DDDD"), "");

        assert_eq!(pass(&mut p, "Gi=2,a=T,m=1;AAAA"), "");
        assert_eq!(pass(&mut p, "Gm=1;BBBB"), "");
        assert_eq!(pass(&mut p, "Gm=0;CCCC"), "");
    }

    #[test]
    fn files_and_shared_memory_are_never_named_to_the_host() {
        let mut p = PaneImages::default();
        for t in ["f", "t", "s"] {
            assert_eq!(pass(&mut p, &format!("Gi=1,a=T,U=1,t={t};L3RtcC94")), "");
        }
        assert!(p.is_empty());
    }

    #[test]
    fn an_image_number_the_host_would_pick_is_dropped() {
        let mut p = PaneImages::default();
        assert_eq!(pass(&mut p, "GI=3,a=T,U=1;AAAA"), "");
        assert_eq!(pass(&mut p, "Ga=T,U=1;AAAA"), "");
        assert_eq!(pass(&mut p, "Gi=0,a=T,U=1;AAAA"), "");
    }

    #[test]
    fn anything_that_is_not_plain_keys_and_base64_is_dropped() {
        let mut p = PaneImages::default();
        for bad in [
            "Gi=1,a=T,U=1;AA\x07AA",
            "Gi=1,a=T,U=1;AA AA",
            "Gi=1,a=T,U=1;AA\u{9c}",
            "Gi=1,a=T\x1b,U=1;AAAA",
            "Gi=1,a=T,U=1,zz;AAAA",
            "Gi=1,ab=T,U=1;AAAA",
            "Gi=1,a=T;U=1;AAAA",
            "Gi=1,a=T,U=1,x=a;b;AAAA",
            "Xi=1",
        ] {
            assert_eq!(pass(&mut p, bad), "", "{bad:?}");
        }
        assert!(p.is_empty());
    }

    #[test]
    fn a_placement_is_passed_only_for_an_image_the_pane_sent() {
        let mut p = PaneImages::default();
        assert_eq!(pass(&mut p, "Gi=5,a=p,U=1,c=3,r=2"), "");
        pass(&mut p, "Gi=5,a=t");
        assert_eq!(
            pass(&mut p, "Gi=5,a=p,U=1,c=3,r=2"),
            "\x1b_Gi=5,a=p,U=1,c=3,r=2,q=2\x1b\\"
        );
        assert_eq!(pass(&mut p, "Gi=5,a=p,c=3,r=2"), "");
    }

    #[test]
    fn delete_all_takes_back_only_what_this_pane_sent() {
        let mut p = PaneImages::default();
        pass(&mut p, "Gi=5,a=t");
        pass(&mut p, "Gi=9,a=t");
        assert_eq!(
            pass(&mut p, "Ga=d,d=A,q=2"),
            "\x1b_Ga=d,d=I,i=5,q=2\x1b\\\x1b_Ga=d,d=I,i=9,q=2\x1b\\"
        );
        assert!(p.is_empty());
        assert_eq!(pass(&mut p, "Ga=d,d=A"), "");
    }

    #[test]
    fn a_delete_by_number_is_passed_for_the_panes_own_images_only() {
        let mut p = PaneImages::default();
        pass(&mut p, "Gi=5,a=t");
        assert_eq!(pass(&mut p, "Ga=d,d=I,i=6"), "");
        assert_eq!(pass(&mut p, "Ga=d,d=I,i=5"), "\x1b_Ga=d,d=I,i=5,q=2\x1b\\");
        assert!(p.is_empty());
    }

    #[test]
    fn a_delete_by_position_is_dropped() {
        let mut p = PaneImages::default();
        pass(&mut p, "Gi=5,a=t");
        for d in [
            "c", "C", "p", "P", "q", "x", "X", "y", "Y", "z", "Z", "n", "N",
        ] {
            assert_eq!(pass(&mut p, &format!("Ga=d,d={d},i=5")), "", "d={d}");
        }
        assert!(!p.is_empty());
    }

    #[test]
    fn queries_and_animation_are_dropped() {
        let mut p = PaneImages::default();
        for a in ["q", "f", "a", "c"] {
            assert_eq!(pass(&mut p, &format!("Gi=5,a={a}")), "", "a={a}");
        }
    }

    #[test]
    fn a_pane_may_have_only_so_many_images_at_the_host() {
        let mut p = PaneImages::default();
        for i in 1..=IMAGES_PER_PANE {
            assert!(!pass(&mut p, &format!("Gi={i},a=t")).is_empty());
        }
        assert_eq!(pass(&mut p, "Gi=1000,a=t"), "");
        assert!(!pass(&mut p, "Gi=3,a=t").is_empty());
    }
}

#[cfg(test)]
mod repeated_keys {
    use super::*;

    #[test]
    fn a_key_given_twice_is_dropped_so_the_host_cannot_read_the_last_one() {
        let mut p = PaneImages::default();
        for bad in [
            // reads a file on the host
            "Gi=1,a=T,U=1,t=d,t=f;L3RtcC94",
            // draws at the host's cursor
            "Gi=1,a=T,U=1,f=24,s=1,v=1,U=0;AAAA",
            // deletes every image on the host screen
            "Gi=1,a=T,U=1,a=d,d=A;AAAA",
            // acts on the image of another pane
            "Gi=4,a=T,U=1,i=99;AAAA",
            "Gi=4,a=p,U=1,i=99",
        ] {
            assert_eq!(pass(&mut p, bad), "", "{bad:?}");
        }
        assert!(p.is_empty());
    }

    #[test]
    fn only_the_keys_of_the_action_are_written_to_the_host() {
        let mut p = PaneImages::default();
        assert_eq!(
            pass(
                &mut p,
                "Gi=1,a=T,U=1,f=24,s=1,v=1,x=5,y=6,X=1,S=9,O=2,H=3,w=1,d=A,q=1;AAAA"
            ),
            "\x1b_Gi=1,a=T,U=1,f=24,s=1,v=1,q=2;AAAA\x1b\\"
        );
        assert_eq!(
            pass(&mut p, "Gi=1,a=p,U=1,c=2,r=2,x=5,H=3,d=A"),
            "\x1b_Gi=1,a=p,U=1,c=2,r=2,q=2\x1b\\"
        );
        assert_eq!(
            pass(&mut p, "Ga=d,d=I,i=1,x=5,y=5,z=4"),
            "\x1b_Ga=d,d=I,i=1,q=2\x1b\\"
        );
    }
}

#[cfg(test)]
mod next_pieces {
    use super::*;

    #[test]
    fn a_next_piece_with_any_key_but_m_ends_the_transfer() {
        for odd in [
            "Gt=f,m=0;L3RtcC94",
            "GS=9,m=0;AAAA",
            "GO=1,m=0;AAAA",
            "GI=1,m=0;AAAA",
        ] {
            let mut p = PaneImages::default();
            assert_eq!(pass(&mut p, "Gi=1,a=T,U=1,m=1;AAAA"), "");
            assert_eq!(pass(&mut p, odd), "", "{odd:?}");
            assert_eq!(pass(&mut p, "Gm=0;CCCC"), "", "{odd:?}: the rest");
        }
    }

    #[test]
    fn a_next_piece_with_a_foreign_key_and_more_to_come_drops_the_rest_too() {
        let mut p = PaneImages::default();
        pass(&mut p, "Gi=1,a=T,U=1,m=1;AAAA");
        assert_eq!(pass(&mut p, "Gt=f,m=1;L3RtcC94"), "");
        assert_eq!(pass(&mut p, "Gm=1;BBBB"), "");
        assert_eq!(pass(&mut p, "Gm=0;CCCC"), "");
    }
}

#[cfg(test)]
mod owners {
    use super::*;

    #[test]
    fn an_image_number_another_pane_has_is_refused() {
        let (mut a, mut b) = (PaneImages::default(), PaneImages::default());
        assert!(!pass_as(&mut a, 1, "Gi=5,a=T,U=1,f=24,s=1,v=1;AAAA").is_empty());
        // Sending it again, placing it, deleting it: all refused for the other pane.
        assert_eq!(pass_as(&mut b, 2, "Gi=5,a=T,U=1,f=24,s=1,v=1;BBBB"), "");
        assert_eq!(pass_as(&mut b, 2, "Gi=5,a=p,U=1,c=1,r=1"), "");
        assert_eq!(pass_as(&mut b, 2, "Ga=d,d=I,i=5"), "");
        assert_eq!(pass_as(&mut b, 2, "Ga=d,d=A"), "");
        assert!(b.is_empty());
        // The owner still has it and gets it back when the pane ends.
        assert!(!a.is_empty());
        assert_eq!(
            OWNERS.with(|o| String::from_utf8(a.take_all(1, &mut o.borrow_mut())).unwrap()),
            "\x1b_Ga=d,d=I,i=5,q=2\x1b\\"
        );
    }

    #[test]
    fn closing_a_pane_takes_back_only_its_own_images_and_frees_the_numbers() {
        let (mut a, mut b) = (PaneImages::default(), PaneImages::default());
        pass_as(&mut a, 1, "Gi=5,a=t");
        pass_as(&mut b, 2, "Gi=6,a=t");
        assert_eq!(
            OWNERS.with(|o| String::from_utf8(b.take_all(2, &mut o.borrow_mut())).unwrap()),
            "\x1b_Ga=d,d=I,i=6,q=2\x1b\\"
        );
        assert!(!pass_as(&mut b, 2, "Gi=7,a=t").is_empty());
        // Number 6 is free: pane 1 may use it now.
        assert!(!pass_as(&mut a, 1, "Gi=6,a=t").is_empty());
    }

    #[test]
    fn a_number_deleted_by_its_owner_is_free_for_others() {
        let (mut a, mut b) = (PaneImages::default(), PaneImages::default());
        pass_as(&mut a, 1, "Gi=5,a=t");
        assert!(!pass_as(&mut a, 1, "Ga=d,d=I,i=5").is_empty());
        assert!(!pass_as(&mut b, 2, "Gi=5,a=t").is_empty());
    }

    #[test]
    fn a_refused_transfer_in_pieces_is_refused_whole() {
        let (mut a, mut b) = (PaneImages::default(), PaneImages::default());
        pass_as(&mut a, 1, "Gi=5,a=t");
        assert_eq!(pass_as(&mut b, 2, "Gi=5,a=T,U=1,m=1;AAAA"), "");
        assert_eq!(pass_as(&mut b, 2, "Gm=1;BBBB"), "");
        assert_eq!(pass_as(&mut b, 2, "Gm=0;CCCC"), "");
    }
}

#[cfg(test)]
mod held {
    use super::*;

    #[test]
    fn two_panes_sending_pieces_in_turn_each_get_their_image_whole() {
        let (mut a, mut b) = (PaneImages::default(), PaneImages::default());
        for (pane, p, id) in [(1u64, &mut a, 1), (2, &mut b, 2)] {
            assert_eq!(pass_as(p, pane, &format!("Gi={id},a=T,U=1,m=1;AAAA")), "");
        }
        assert_eq!(pass_as(&mut a, 1, "Gm=1;BBBB"), "");
        assert_eq!(pass_as(&mut b, 2, "Gm=1;DDDD"), "");
        let whole_a = pass_as(&mut a, 1, "Gm=0;CCCC");
        let whole_b = pass_as(&mut b, 2, "Gm=0;EEEE");
        assert_eq!(
            whole_a,
            "\x1b_Gi=1,a=T,U=1,m=1,q=2;AAAA\x1b\\\x1b_Gm=1,q=2;BBBB\x1b\\\x1b_Gm=0,q=2;CCCC\x1b\\"
        );
        assert_eq!(
            whole_b,
            "\x1b_Gi=2,a=T,U=1,m=1,q=2;AAAA\x1b\\\x1b_Gm=1,q=2;DDDD\x1b\\\x1b_Gm=0,q=2;EEEE\x1b\\"
        );
    }

    #[test]
    fn a_transfer_broken_by_another_command_is_never_written() {
        let mut p = PaneImages::default();
        assert_eq!(pass(&mut p, "Gi=1,a=T,U=1,m=1;AAAA"), "");
        assert!(!pass(&mut p, "Gi=2,a=t").is_empty());
        // What was held is gone: the late last piece is nothing.
        assert_eq!(pass(&mut p, "Gm=0;CCCC"), "");
    }

    #[test]
    fn a_pane_that_goes_past_the_limit_loses_the_whole_transfer() {
        let mut p = PaneImages::default();
        let piece = format!("Gm=1;{}", "A".repeat(60 * 1024));
        assert_eq!(
            pass(
                &mut p,
                &format!("Gi=1,a=T,U=1,m=1;{}", "A".repeat(60 * 1024))
            ),
            ""
        );
        for _ in 0..(HELD_LIMIT / (60 * 1024) + 2) {
            assert_eq!(pass(&mut p, &piece), "");
        }
        assert_eq!(pass(&mut p, "Gm=0;CCCC"), "");
        // The next transfer is fine.
        assert!(!pass(&mut p, "Gi=2,a=t").is_empty());
    }

    #[test]
    fn a_pane_that_closes_in_the_middle_leaves_nothing_held() {
        let mut p = PaneImages::default();
        pass(&mut p, "Gi=1,a=T,U=1,m=1;AAAA");
        OWNERS.with(|o| p.take_all(1, &mut o.borrow_mut()));
        assert_eq!(pass(&mut p, "Gm=0;CCCC"), "");
    }
}
