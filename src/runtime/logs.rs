//! Both pipes drain independently. A reader never waits for a window, or for
//! the other reader to reach the end of a line.

use std::collections::VecDeque;
use std::io::{self, PipeReader, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::thread;
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_LINE: usize = 16 * 1024;
const MAX_LINES: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stream {
    Stdout,
    Stderr,
    System,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub id: u64,
    pub time: String,
    pub stream: Stream,
    pub text: String,
}

#[derive(Default)]
struct History {
    entries: VecDeque<Arc<LogLine>>,
    limit: usize,
    bytes: usize,
    sequence: u64,
}

impl History {
    fn trim(&mut self) {
        while self.entries.len() > self.limit || self.bytes > MAX_BYTES {
            if let Some(old) = self.entries.pop_front() {
                self.bytes -= old.text.len();
            }
        }
    }

    fn push(&mut self, stream: Stream, time: &str, text: String) -> u64 {
        self.sequence += 1;
        self.bytes += text.len();
        self.entries.push_back(Arc::new(LogLine {
            id: self.sequence,
            stream,
            time: time.to_owned(),
            text,
        }));
        self.trim();
        self.sequence
    }
}

struct Shared {
    history: Mutex<History>,
    revision: AtomicU64,
}

/// A bounded, per-project history. Clones access the same history.
#[derive(Clone)]
pub struct LogBuffer(Arc<Shared>);

impl LogBuffer {
    pub fn new(limit: usize) -> Self {
        Self(Arc::new(Shared {
            history: Mutex::new(History {
                limit: limit.clamp(1, MAX_LINES),
                ..History::default()
            }),
            revision: AtomicU64::new(0),
        }))
    }

    fn history(&self) -> MutexGuard<'_, History> {
        self.0.history.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn revision(&self) -> u64 {
        self.0.revision.load(Ordering::Acquire)
    }

    fn changed(&self) {
        self.0.revision.fetch_add(1, Ordering::Release);
    }

    pub fn set_limit(&self, limit: usize) {
        let mut history = self.history();
        history.limit = limit.clamp(1, MAX_LINES);
        history.trim();
        self.changed();
    }

    pub fn clear(&self) {
        let mut history = self.history();
        history.entries.clear();
        history.bytes = 0;
        self.changed();
    }

    /// Ordered oldest first. Holding these references doesn't lock the pipes.
    pub fn shared_snapshot(&self) -> Vec<Arc<LogLine>> {
        self.history().entries.iter().cloned().collect()
    }

    /// A busy writer must never block the UI. Keep displaying the previous
    /// snapshot and retry next update without advancing its revision on None.
    pub fn try_shared_snapshot(&self) -> Option<Vec<Arc<LogLine>>> {
        let history = match self.0.history.try_lock() {
            Ok(history) => history,
            Err(TryLockError::WouldBlock) => return None,
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
        };
        Some(history.entries.iter().cloned().collect())
    }

    pub fn snapshot(&self) -> Vec<LogLine> {
        self.shared_snapshot()
            .iter()
            .map(|line| (**line).clone())
            .collect()
    }

    pub fn note(&self, text: &str) {
        let text = &text[..text.floor_char_boundary(MAX_LINE)];
        self.history()
            .push(Stream::System, &timestamp(), text.to_owned());
        self.changed();
    }

    pub(super) fn listen(
        &self,
        read: &PipeReader,
        stream: Stream,
    ) -> io::Result<thread::JoinHandle<()>> {
        let mut pipe = read.try_clone()?;
        let logs = self.clone();
        thread::Builder::new()
            .name(format!("log-{stream:?}"))
            .spawn(move || {
                let mut decoder = Decoder::default();
                let mut block = [0; 16 * 1024];
                loop {
                    match pipe.read(&mut block) {
                        Ok(0) => break,
                        Ok(n) => logs.write(&mut decoder, stream, &block[..n]),
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(error) => {
                            logs.note(&format!("Could not read {stream:?}: {error}"));
                            break;
                        }
                    }
                }
            })
    }

    fn write(&self, decoder: &mut Decoder, stream: Stream, bytes: &[u8]) {
        let time = timestamp();
        let mut history = self.history();
        // A prompt without a newline must be visible. Replace that preview when
        // the next bytes arrive; never resurrect a cleared or evicted line.
        if let Some(id) = decoder.preview.take() {
            if let Some(index) = history.entries.iter().rposition(|line| line.id == id) {
                if let Some(line) = history.entries.remove(index) {
                    history.bytes -= line.text.len();
                }
            } else {
                decoder.reset_line();
            }
        }
        for &byte in bytes {
            if decoder.accept(byte) {
                history.push(stream, &time, decoder.text());
                decoder.reset_line();
            }
        }
        if !decoder.line.is_empty() {
            decoder.preview = Some(history.push(stream, &time, decoder.text()));
        }
        self.changed();
    }
}

fn timestamp() -> String {
    let mut time = SYSTEMTIME::default();
    // SAFETY: GetLocalTime writes one initialized SYSTEMTIME at this address.
    unsafe { GetLocalTime(&mut time) };
    format!("{:02}:{:02}:{:02}", time.wHour, time.wMinute, time.wSecond)
}

#[derive(Default)]
enum Escape {
    #[default]
    None,
    Start,
    Csi,
    String,
    StringEnd,
    Charset,
}

/// Remove terminal controls (including OSC hyperlinks) even across pipe reads.
/// A missing terminator cannot suppress subsequent lines or grow the buffer.
#[derive(Default)]
struct Decoder {
    line: Vec<u8>,
    preview: Option<u64>,
    escape: Escape,
    truncated: bool,
    previous_cr: bool,
}

impl Decoder {
    fn text(&self) -> String {
        let mut text = String::from_utf8_lossy(&self.line).into_owned();
        if self.truncated {
            text.push_str(" … [truncated]");
        }
        text
    }

    fn reset_line(&mut self) {
        self.line.clear();
        self.truncated = false;
    }

    fn accept(&mut self, byte: u8) -> bool {
        let cr = std::mem::replace(&mut self.previous_cr, byte == b'\r');
        if matches!(byte, b'\r' | b'\n') {
            self.escape = Escape::None;
            return !(cr && byte == b'\n');
        }
        self.escape = match self.escape {
            Escape::Start => match byte {
                b'[' => Escape::Csi,
                b']' | b'P' | b'X' | b'^' | b'_' => Escape::String,
                b'(' | b')' | b'*' | b'+' => Escape::Charset,
                _ => Escape::None,
            },
            Escape::Csi if !(0x40..=0x7e).contains(&byte) => Escape::Csi,
            Escape::Csi | Escape::Charset => Escape::None,
            Escape::StringEnd if byte == b'\\' => Escape::None,
            Escape::String | Escape::StringEnd => match byte {
                7 => Escape::None,
                27 => Escape::StringEnd,
                _ => Escape::String,
            },
            Escape::None if byte == 27 => Escape::Start,
            Escape::None => {
                if byte == b'\t' || (byte >= 32 && byte != 127) {
                    if self.line.len() < MAX_LINE {
                        self.line.push(byte);
                    } else {
                        self.truncated = true;
                    }
                }
                Escape::None
            }
        };
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_log_snapshot_defers_instead_of_waiting() {
        let logs = LogBuffer::new(1);
        logs.note("ready");
        let writer = logs.history();
        assert!(logs.try_shared_snapshot().is_none());
        drop(writer);
        assert_eq!(logs.try_shared_snapshot().unwrap()[0].text, "ready");
    }

    #[test]
    fn escapes_partial_utf8_and_crlf_survive_chunk_boundaries() {
        let logs = LogBuffer::new(4);
        let mut decoder = Decoder::default();
        for part in [
            &b"\x1b[3"[..],
            b"1merr\xc3",
            b"\xb3r\x1b[0m\r",
            b"\n\x1b]8;;https://invalid\x1b",
            b"\\link\x1b]8;;\x07\nworking",
        ] {
            logs.write(&mut decoder, Stream::Stderr, part);
        }
        let lines = logs.snapshot();
        let texts: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["errór", "link", "working"]);
        assert!(lines.iter().all(|line| line.stream == Stream::Stderr));
        logs.clear();
        logs.write(&mut decoder, Stream::Stderr, b"done\n");
        assert_eq!(logs.snapshot()[0].text, "done");
    }

    #[test]
    fn line_and_byte_limits_hold_for_unterminated_and_many_lines() {
        let logs = LogBuffer::new(MAX_LINES);
        let mut decoder = Decoder::default();
        let block = vec![b'x'; MAX_LINE + 1];
        for _ in 0..300 {
            logs.write(&mut decoder, Stream::Stdout, &block);
            logs.write(&mut decoder, Stream::Stdout, b"\n");
        }
        assert!(logs.history().bytes <= MAX_BYTES);
        assert!(logs.shared_snapshot()[0].text.ends_with("[truncated]"));
        let previous = logs.revision();
        logs.set_limit(2);
        logs.note("last");
        assert!(logs.revision() > previous);
        let lines = logs.shared_snapshot();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].text, "last");
    }
}
