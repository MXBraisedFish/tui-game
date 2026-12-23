//! Negotiate keyboard reporting before allowing any event consumer to read the terminal.

/// The result of keyboard negotiation for the current terminal session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyboardEnhancementStatus {
  /// There is no active session or a probe was skipped on an unsafe transport.
  #[default]
  Disabled,
  /// The terminal returned device attributes without a preceding keyboard report.
  Unsupported,
  /// The Windows console supplies native key transitions.
  WindowsNative,
  /// The terminal confirmed support and accepted a complete enhancement push.
  KittyEnhanced,
  /// The exchange did not finish within its single deadline.
  ProbeTimedOut,
  /// Terminal I/O, response validation or the enhancement push failed.
  ProbeFailed,
}

#[cfg(windows)]
pub(super) fn negotiate() -> KeyboardEnhancementStatus {
  KeyboardEnhancementStatus::WindowsNative
}

#[cfg(unix)]
pub(super) fn negotiate() -> KeyboardEnhancementStatus {
  use KeyboardEnhancementStatus::*;
  use std::{
    env,
    fs::OpenOptions,
    io::{self, IsTerminal},
    os::unix::fs::OpenOptionsExt,
    time::{Duration, Instant},
  };

  // Keep the nonblocking flag local to an independent descriptor. Never change the
  // file status flags shared by the host's stdin or its parent process.
  let nonblocking = if cfg!(target_os = "macos") {
    0x0004
  } else if cfg!(all(
    target_os = "linux",
    any(
      target_arch = "x86",
      target_arch = "x86_64",
      target_arch = "aarch64",
      target_arch = "arm",
      target_arch = "riscv64",
      target_arch = "powerpc64",
      target_arch = "s390x"
    )
  )) {
    0x0800
  } else {
    // Do not guess O_NONBLOCK on other ABIs.
    return Disabled;
  };
  if !io::stdin().is_terminal()
    || !io::stdout().is_terminal()
    || [
      "SSH_TTY",
      "SSH_CONNECTION",
      "TMUX",
      "STY",
      "WSL_DISTRO_NAME",
      "WSL_INTEROP",
    ]
    .iter()
    .any(|name| env::var_os(name).is_some())
    || env::var("TERM").is_ok_and(|term| matches!(term.as_str(), "dumb" | "linux"))
  {
    return Disabled;
  }
  let deadline = Instant::now() + Duration::from_millis(150);
  let Ok(mut tty) = OpenOptions::new()
    .read(true)
    .write(true)
    .custom_flags(nonblocking)
    .open("/dev/tty")
  else {
    return ProbeFailed;
  };
  probe::negotiate_on(&mut tty, deadline)
}

#[cfg(any(unix, test))]
mod probe {
  use super::KeyboardEnhancementStatus::{self, *};
  use crossterm::{
    Command,
    event::{KeyboardEnhancementFlags as Flags, PushKeyboardEnhancementFlags},
  };
  use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
  };

  const QUERY: &[u8] = b"\x1b[?u\x1b[c";

  // The device-attributes reply terminates the probe. A flags reply alone is insufficient.
  pub(super) fn negotiate_on(
    tty: &mut (impl Read + Write),
    deadline: Instant,
  ) -> KeyboardEnhancementStatus {
    match exchange(tty, deadline) {
      Ok(status) => status,
      Err(error) if error.kind() == io::ErrorKind::TimedOut => ProbeTimedOut,
      Err(_) => ProbeFailed,
    }
  }

  fn exchange(
    tty: &mut (impl Read + Write),
    deadline: Instant,
  ) -> io::Result<KeyboardEnhancementStatus> {
    send(tty, QUERY, deadline)?;
    let mut flags_seen = false;
    let mut reply = Vec::with_capacity(64);
    loop {
      // Read just through the final byte, leaving subsequent input for the event reader.
      let mut byte = [0];
      if retry_until(deadline, || tty.read(&mut byte))? == 0 {
        return Ok(ProbeFailed);
      }
      if Instant::now() >= deadline {
        return Ok(ProbeTimedOut);
      }
      let byte = byte[0];
      match reply.len() {
        0..=2 if byte == b"\x1b[?"[reply.len()] => reply.push(byte),
        0..=2 => return Ok(ProbeFailed),
        3..=127 if byte.is_ascii_digit() || byte == b';' => reply.push(byte),
        _ => {
          let parameters = &reply[3..];
          if parameters
            .split(|&b| b == b';')
            .any(|field| field.is_empty())
          {
            return Ok(ProbeFailed);
          }
          match byte {
            b'u'
              if !flags_seen
                && std::str::from_utf8(parameters)
                  .ok()
                  .and_then(|s| s.parse::<u8>().ok())
                  .is_some() =>
            {
              flags_seen = true;
              reply.clear();
            }
            b'c' if !flags_seen => return Ok(Unsupported),
            b'c' => break,
            _ => return Ok(ProbeFailed),
          }
        }
      }
    }
    let mut push = String::new();
    PushKeyboardEnhancementFlags(
      Flags::DISAMBIGUATE_ESCAPE_CODES
        | Flags::REPORT_EVENT_TYPES
        | Flags::REPORT_ALL_KEYS_AS_ESCAPE_CODES,
    )
    .write_ansi(&mut push)
    .map_err(io::Error::other)?;
    send(tty, push.as_bytes(), deadline)?;
    Ok(KittyEnhanced)
  }

  fn send(tty: &mut impl Write, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
      let written = retry_until(deadline, || tty.write(bytes))?;
      if written == 0 {
        return Err(io::ErrorKind::WriteZero.into());
      }
      bytes = &bytes[written..];
    }
    // The production transport is an unbuffered File. Its final successful write
    // commits the push even if the deadline expires immediately afterwards.
    Ok(())
  }

  fn retry_until<T>(
    deadline: Instant,
    mut operation: impl FnMut() -> io::Result<T>,
  ) -> io::Result<T> {
    loop {
      if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
      }
      match operation() {
        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
          std::thread::sleep(
            deadline
              .saturating_duration_since(Instant::now())
              .min(Duration::from_millis(2)),
          );
        }
        result => return result,
      }
    }
  }

  #[cfg(test)]
  mod tests {
    use super::*;

    #[derive(Default)]
    struct ScriptedTty {
      input: &'static [u8],
      output: Vec<u8>,
      stall_writes: bool,
      fail_push: bool,
    }
    impl Read for ScriptedTty {
      fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.input.is_empty() {
          return Err(io::ErrorKind::WouldBlock.into());
        }
        self.input.read(buf)
      }
    }
    impl Write for ScriptedTty {
      fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.stall_writes {
          return Err(io::ErrorKind::WouldBlock.into());
        }
        if self.fail_push && self.output.len() >= QUERY.len() {
          return Err(io::ErrorKind::BrokenPipe.into());
        }
        let count = buf.len().min(2);
        self.output.extend_from_slice(&buf[..count]);
        Ok(count)
      }
      fn flush(&mut self) -> io::Result<()> {
        Ok(())
      }
    }

    #[test]
    fn only_a_complete_ordered_exchange_enables_reporting() {
      for (input, status) in [
        (b"\x1b[?1;2c\x1b[?0u".as_slice(), Unsupported),
        (b"\x1b[?0u\x1b[?1;2cZ", KittyEnhanced),
        (b"\x1b[?11u\x1b[?62;4;6cZ", KittyEnhanced),
        (b"\x1b[?u\x1b[?1c", ProbeFailed),
        (b"\x1b[?256u\x1b[?1c", ProbeFailed),
        (b"\x1b[?1u\x1b[?;c", ProbeFailed),
        (b"\x1b[?1u\x1b[?0u", ProbeFailed),
        (b"unexpected", ProbeFailed),
      ] {
        let mut tty = ScriptedTty {
          input,
          ..Default::default()
        };
        assert_eq!(
          negotiate_on(&mut tty, Instant::now() + Duration::from_millis(150)),
          status
        );
        if status == KittyEnhanced {
          assert_eq!(tty.output, b"\x1b[?u\x1b[c\x1b[>11u");
          assert_eq!(tty.input, b"Z");
        } else {
          assert_eq!(tty.output, QUERY);
        }
      }
    }

    #[test]
    fn timeout_covers_writes_silence_and_missing_device_attributes() {
      for (input, stall_writes) in [(b"".as_slice(), true), (b"", false), (b"\x1b[?11u", false)] {
        let mut tty = ScriptedTty {
          input,
          stall_writes,
          ..Default::default()
        };
        let start = Instant::now();
        assert_eq!(
          negotiate_on(&mut tty, start + Duration::from_millis(10)),
          ProbeTimedOut
        );
        assert!(start.elapsed() < Duration::from_millis(150));
        assert!(tty.output.len() <= QUERY.len());
      }
    }

    #[test]
    fn rejected_push_does_not_activate_enhancement() {
      let mut tty = ScriptedTty {
        input: b"\x1b[?0u\x1b[?1c",
        fail_push: true,
        ..Default::default()
      };
      assert_eq!(
        negotiate_on(&mut tty, Instant::now() + Duration::from_millis(150)),
        ProbeFailed
      );
      assert_eq!(tty.output, QUERY);
    }
  }
}
