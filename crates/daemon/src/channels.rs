//! The channels of `arcade wait-for`, which work as those of `tmux wait-for` do.
//!
//! A command waits for a channel and another one signals it. A signal that finds nobody waiting
//! is kept for the next one that waits (one signal is kept, not a count of them, as in tmux). A
//! channel can also be locked and unlocked, which is a mutual exclusion between scripts: the
//! lock belongs to the channel, not to the command that took it, so a script may lock and a
//! later one unlock.
//!
//! This holds only who is waiting (by the number of the client's connection) and the state; the
//! daemon answers the clients. The number of channels and of the commands that wait are limited,
//! so that scripts that go wrong cannot make the daemon grow.

use std::collections::{HashMap, VecDeque};

/// Channels that exist at once.
pub const MAX_CHANNELS: usize = 256;

/// The longest name of a channel, in bytes.
pub const MAX_NAME: usize = 128;

#[derive(Default)]
struct Channel {
    /// A signal came when nobody waited, and the next wait takes it.
    signalled: bool,
    locked: bool,
    waiting: Vec<u64>,
    wanting_lock: VecDeque<u64>,
}

impl Channel {
    fn is_unused(&self) -> bool {
        !self.signalled && !self.locked && self.waiting.is_empty() && self.wanting_lock.is_empty()
    }
}

/// What a command that waits, or locks, got.
#[derive(Debug, PartialEq, Eq)]
pub enum Got {
    /// It went through at once.
    Now,
    /// It waits: the daemon answers when the channel lets it go.
    Later,
}

#[derive(Default)]
pub struct Channels {
    channels: HashMap<String, Channel>,
}

fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("the channel has no name".to_string());
    }
    if name.len() > MAX_NAME {
        return Err(format!("the name of a channel is at most {MAX_NAME} bytes"));
    }
    if name.chars().any(char::is_control) {
        return Err("the name of a channel has a control character".to_string());
    }
    Ok(())
}

impl Channels {
    /// Channels that hold something.
    pub fn count(&self) -> usize {
        self.channels.len()
    }

    /// Commands that wait now, for a signal or for a lock.
    pub fn waiting(&self) -> usize {
        self.channels
            .values()
            .map(|c| c.waiting.len() + c.wanting_lock.len())
            .sum()
    }

    fn entry(&mut self, name: &str) -> Result<&mut Channel, String> {
        check_name(name)?;
        if !self.channels.contains_key(name) && self.channels.len() >= MAX_CHANNELS {
            return Err(format!(
                "too many channels: at most {MAX_CHANNELS} at once (signal or unlock the ones no longer used)"
            ));
        }
        Ok(self.channels.entry(name.to_string()).or_default())
    }

    fn tidy(&mut self, name: &str) {
        if self.channels.get(name).is_some_and(Channel::is_unused) {
            self.channels.remove(name);
        }
    }

    /// `wait-for <channel>`: through at once when a signal waits, else it waits for one.
    pub fn wait(&mut self, name: &str, client: u64) -> Result<Got, String> {
        let channel = self.entry(name)?;
        if channel.signalled {
            channel.signalled = false;
            self.tidy(name);
            return Ok(Got::Now);
        }
        channel.waiting.push(client);
        Ok(Got::Later)
    }

    /// `wait-for -S <channel>`: lets every command that waits go, and returns them; with none
    /// waiting the signal is kept for the next one.
    pub fn signal(&mut self, name: &str) -> Result<Vec<u64>, String> {
        let channel = self.entry(name)?;
        let released = std::mem::take(&mut channel.waiting);
        if released.is_empty() {
            channel.signalled = true;
        }
        self.tidy(name);
        Ok(released)
    }

    /// `wait-for -L <channel>`: takes the lock, or waits for it to be let go.
    pub fn lock(&mut self, name: &str, client: u64) -> Result<Got, String> {
        let channel = self.entry(name)?;
        if channel.locked {
            channel.wanting_lock.push_back(client);
            return Ok(Got::Later);
        }
        channel.locked = true;
        Ok(Got::Now)
    }

    /// `wait-for -U <channel>`: lets the lock go. The command that waited longest for it, if
    /// there is one, gets it (and is returned: the daemon answers it).
    pub fn unlock(&mut self, name: &str) -> Result<Option<u64>, String> {
        check_name(name)?;
        let Some(channel) = self.channels.get_mut(name).filter(|c| c.locked) else {
            return Err(format!("channel {name} is not locked"));
        };
        let next = channel.wanting_lock.pop_front();
        channel.locked = next.is_some();
        self.tidy(name);
        Ok(next)
    }

    /// A client went away: it waits no longer. A lock it took stays, as in tmux.
    pub fn forget_client(&mut self, client: u64) {
        for channel in self.channels.values_mut() {
            channel.waiting.retain(|c| *c != client);
            channel.wanting_lock.retain(|c| *c != client);
        }
        self.channels.retain(|_, c| !c.is_unused());
    }

    /// Every client that waits, for a daemon that stops: the channels are left empty.
    pub fn take_all_waiting(&mut self) -> Vec<u64> {
        let mut clients = Vec::new();
        for channel in self.channels.values_mut() {
            clients.append(&mut channel.waiting);
            clients.extend(channel.wanting_lock.drain(..));
        }
        self.channels.retain(|_, c| !c.is_unused());
        clients
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_ends_with_a_signal_and_every_waiter_goes_at_once() {
        let mut c = Channels::default();
        assert_eq!(c.wait("done", 1), Ok(Got::Later));
        assert_eq!(c.wait("done", 2), Ok(Got::Later));
        assert_eq!(c.waiting(), 2);
        assert_eq!(c.signal("done"), Ok(vec![1, 2]));
        assert_eq!((c.waiting(), c.count()), (0, 0));
    }

    #[test]
    fn a_signal_with_nobody_waiting_is_kept_once_for_the_next_wait() {
        let mut c = Channels::default();
        assert_eq!(c.signal("done"), Ok(vec![]));
        assert_eq!(c.signal("done"), Ok(vec![]));
        assert_eq!(c.count(), 1);
        assert_eq!(c.wait("done", 1), Ok(Got::Now));
        // One was kept, not two: the next wait waits.
        assert_eq!(c.wait("done", 2), Ok(Got::Later));
        assert_eq!(c.signal("done"), Ok(vec![2]));
        assert_eq!(c.count(), 0);
    }

    #[test]
    fn a_lock_is_taken_by_one_and_handed_to_the_one_that_waited_longest() {
        let mut c = Channels::default();
        assert_eq!(c.lock("l", 1), Ok(Got::Now));
        assert_eq!(c.lock("l", 2), Ok(Got::Later));
        assert_eq!(c.lock("l", 3), Ok(Got::Later));
        assert_eq!(c.unlock("l"), Ok(Some(2)));
        assert_eq!(c.unlock("l"), Ok(Some(3)));
        assert_eq!(c.unlock("l"), Ok(None));
        assert!(c.unlock("l").unwrap_err().contains("not locked"));
        assert_eq!(c.count(), 0);
        assert!(c.unlock("never").unwrap_err().contains("not locked"));
    }

    #[test]
    fn a_client_that_goes_away_waits_no_longer_but_its_lock_stays() {
        let mut c = Channels::default();
        c.wait("a", 1).unwrap();
        c.lock("b", 1).unwrap();
        c.lock("b", 2).unwrap();
        c.forget_client(2);
        c.forget_client(1);
        assert_eq!(c.waiting(), 0);
        // The lock was the first command's and stays until it is let go.
        assert_eq!(c.count(), 1);
        assert_eq!(c.unlock("b"), Ok(None));
        assert_eq!(c.count(), 0);
    }

    #[test]
    fn names_and_numbers_have_limits() {
        let mut c = Channels::default();
        assert!(c.wait("", 1).is_err());
        assert!(c.wait(&"x".repeat(MAX_NAME + 1), 1).is_err());
        assert!(c.signal("a\nb").is_err());
        for n in 0..MAX_CHANNELS {
            c.wait(&format!("c{n}"), n as u64).unwrap();
        }
        let why = c.wait("one-more", 9999).unwrap_err();
        assert!(why.contains("too many channels"), "{why}");
        // A channel that exists is still usable at the limit.
        assert_eq!(c.signal("c0"), Ok(vec![0]));
        assert_eq!(c.wait("one-more", 9999), Ok(Got::Later));
        assert_eq!(c.take_all_waiting().len(), MAX_CHANNELS);
        assert_eq!((c.waiting(), c.count()), (0, 0));
    }
}
