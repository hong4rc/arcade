//! Writing to the socket between the daemon and a client when the system is short of memory.
//!
//! macOS answers a write on a Unix socket with `ENOBUFS` ("No buffer space available") when the
//! kernel cannot get memory for it at that moment, even with room in the socket. That is a wait,
//! not the end of the connection: both sides try again a little later.

use std::io::{self, Write};
use std::time::{Duration, Instant};

/// How long a side waits before it tries a write that the system had no memory for again.
pub const NO_BUFFER_RETRY: Duration = Duration::from_millis(10);

/// What a failed write means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteFailure {
    /// Interrupted by a signal: write again now.
    Again,
    /// The socket is full: the other side has to read first, and the socket says when it did.
    Full,
    /// The system had no memory for the write: try again after `NO_BUFFER_RETRY`, since nothing
    /// will say when memory is back.
    NoMemory,
    /// The connection is over.
    Closed,
}

pub fn classify(e: &io::Error) -> WriteFailure {
    match e.kind() {
        io::ErrorKind::Interrupted => WriteFailure::Again,
        io::ErrorKind::WouldBlock => WriteFailure::Full,
        _ if e.raw_os_error() == Some(libc::ENOBUFS) => WriteFailure::NoMemory,
        _ => WriteFailure::Closed,
    }
}

/// Write all of `bytes` to a blocking writer, waiting while the system has no memory for it, for
/// at most `patience` in all.
pub fn write_all_patiently(
    writer: &mut impl Write,
    bytes: &[u8],
    patience: Duration,
) -> io::Result<()> {
    let give_up = Instant::now() + patience;
    let mut rest = bytes;
    while !rest.is_empty() {
        match writer.write(rest) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => rest = &rest[n..],
            Err(e) => match classify(&e) {
                WriteFailure::Again => {}
                WriteFailure::NoMemory if Instant::now() < give_up => {
                    std::thread::sleep(NO_BUFFER_RETRY);
                }
                _ => return Err(e),
            },
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_buffer_space() -> io::Error {
        io::Error::from_raw_os_error(libc::ENOBUFS)
    }

    #[test]
    fn no_memory_is_a_wait_and_not_the_end_of_the_connection() {
        assert_eq!(classify(&no_buffer_space()), WriteFailure::NoMemory);
        assert_eq!(
            classify(&io::ErrorKind::WouldBlock.into()),
            WriteFailure::Full
        );
        assert_eq!(
            classify(&io::ErrorKind::Interrupted.into()),
            WriteFailure::Again
        );
        assert_eq!(
            classify(&io::ErrorKind::BrokenPipe.into()),
            WriteFailure::Closed
        );
    }

    /// A writer that has no memory for the first `refusals` writes, then takes two bytes at a
    /// time.
    struct Short {
        refusals: usize,
        written: Vec<u8>,
    }

    impl Write for Short {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.refusals > 0 {
                self.refusals -= 1;
                return Err(no_buffer_space());
            }
            let n = buf.len().min(2);
            self.written.extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_write_waits_out_a_short_lack_of_memory_and_gives_up_on_a_long_one() {
        let mut short = Short {
            refusals: 3,
            written: Vec::new(),
        };
        write_all_patiently(&mut short, b"hello", Duration::from_secs(5)).unwrap();
        assert_eq!(short.written, b"hello");

        let mut never = Short {
            refusals: usize::MAX,
            written: Vec::new(),
        };
        let started = Instant::now();
        let e = write_all_patiently(&mut never, b"hello", Duration::from_millis(50)).unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::ENOBUFS));
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
