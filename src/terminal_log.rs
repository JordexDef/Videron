//! Bounded UTF-8 transcript shared by the Python terminal and its copy action.
//! Store text once and index display rows, including soft wraps, without allocating
//! a String per write or per line. The UI only reads the rows it can display.
use std::collections::VecDeque;

pub const LIMIT: usize = 1 << 20;
const WRAP: usize = 512;

// A row can include a prompt and a local echo, or a traceback following stdout.
// The most prominent stream determines the row's color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Out,
    Input,
    Info,
    Err,
}

struct Row {
    start: u32,
    kind: Kind,
}

#[derive(Default)]
pub struct Log {
    data: String,
    rows: VecDeque<Row>,
    tail_chars: usize,
    discarded: usize,
    truncated: bool,
}

impl Log {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Dropped process output creates a gap. Do not join text across it.
    pub fn truncate_notice(&mut self) {
        self.truncated = true;
        self.discarded = self.discarded.saturating_add(self.rows.len());
        self.rows.clear();
        self.data.clear();
        self.tail_chars = 0;
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn discarded(&self) -> usize {
        self.discarded
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    fn start(&self, index: usize) -> usize {
        self.rows
            .get(index)
            .map_or(self.data.len(), |r| r.start as usize)
    }

    pub fn bytes(&self) -> usize {
        self.data.len() - self.start(0)
    }

    /// Original retained output, including hard line endings but no soft wraps.
    pub fn text(&self) -> String {
        self.data[self.start(0)..].to_owned()
    }

    pub fn line(&self, index: usize) -> (Kind, &str) {
        let Some(row) = self.rows.get(index) else {
            return (Kind::Out, "");
        };
        let s = &self.data[row.start as usize..self.start(index + 1)];
        (row.kind, s.trim_end_matches(['\r', '\n']))
    }

    fn make_room(&mut self, incoming: usize) {
        let excess = (self.bytes() + incoming).saturating_sub(LIMIT);
        self.truncated |= excess > 0;
        let cut = self.start(0) + excess;
        // Evict whole display rows. At most one extra row (512 scalars and
        // its terminator) is lost, and visible rows stay stable when scrolled.
        if excess != 0 {
            // Row offsets increase even across the deque's wrap point.
            // Find the retained suffix in O(log rows) and discard the entire
            // prefix at once, including runs of thousands of blank lines.
            let count = if self.start(1) >= cut {
                1
            } else {
                self.rows.partition_point(|row| (row.start as usize) < cut)
            };
            self.rows.drain(..count);
            self.discarded = self.discarded.saturating_add(count);
        }
        if self.rows.is_empty() {
            self.data.clear();
            self.tail_chars = 0;
        } else if self.data.len() + incoming > 2 * LIMIT {
            // Amortize compaction over at least one full transcript's worth
            // of writes, even for programs printing one character at a time.
            let prefix = self.start(0);
            self.data.drain(..prefix);
            for row in &mut self.rows {
                row.start -= prefix as u32;
            }
        }
    }

    // With no line ending we only need the byte offsets of soft wraps. Skip
    // scalar runs using the standard UTF-8 iterator instead of decoding every
    // character, checking for CRLF and updating row state at each position.
    fn push_unbroken(&mut self, kind: Kind, s: &str) {
        let mut iter = s.chars();
        while !iter.as_str().is_empty() {
            if self.tail_chars == 0 || self.tail_chars == WRAP {
                self.rows.push_back(Row {
                    start: (self.data.len() + s.len() - iter.as_str().len()) as u32,
                    kind,
                });
                self.tail_chars = 0;
            } else if let Some(row) = self.rows.back_mut() {
                row.kind = row.kind.max(kind);
            }
            let remaining = iter.as_str();
            if iter.nth(WRAP - self.tail_chars - 1).is_none() {
                self.tail_chars += remaining.chars().count();
                break;
            }
            self.tail_chars = WRAP;
        }
        self.data.push_str(s);
    }

    pub fn push(&mut self, kind: Kind, mut s: &str) {
        if s.is_empty() {
            return;
        }
        if s.len() > LIMIT {
            self.truncate_notice();
            s = &s[s.ceil_char_boundary(s.len() - LIMIT)..];
        }
        self.make_room(s.len());
        if s.len() >= WRAP && !s.as_bytes().contains(&b'\n') && !s.as_bytes().contains(&b'\r') {
            return self.push_unbroken(kind, s);
        }
        if s.len() >= WRAP
            && s.is_ascii()
            && !s.as_bytes().contains(&b'\r')
            && !self.data.ends_with('\r')
        {
            self.index_ascii(kind, s.as_bytes());
        } else {
            self.index(kind, s);
        }
        self.data.push_str(s);
    }

    // One byte per column and LF is the only delimiter in this path.
    // Include a newline just beyond the wrap boundary in the preceding row.
    fn index_ascii(&mut self, kind: Kind, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            if self.tail_chars == 0 || (self.tail_chars == WRAP && bytes[i] != b'\n') {
                self.rows.push_back(Row {
                    start: (self.data.len() + i) as u32,
                    kind,
                });
                self.tail_chars = 0;
            } else if i == 0
                && bytes[i] != b'\n'
                && let Some(row) = self.rows.back_mut()
            {
                row.kind = row.kind.max(kind);
            }
            if bytes[i] == b'\n' {
                i += 1;
                self.tail_chars = 0;
                continue;
            }
            let end = (i + WRAP - self.tail_chars).min(bytes.len());
            if let Some(n) = bytes[i..end].iter().position(|&b| b == b'\n') {
                i += n + 1;
                self.tail_chars = 0;
            } else if bytes.get(end) == Some(&b'\n') {
                i = end + 1;
                self.tail_chars = 0;
            } else {
                self.tail_chars += end - i;
                i = end;
            }
        }
    }

    fn index(&mut self, kind: Kind, s: &str) {
        let mut cr = self.data.ends_with('\r');
        let mut chars = self.tail_chars;
        for (i, ch) in s.char_indices() {
            if cr && ch == '\n' {
                cr = false;
                continue;
            }
            cr = ch == '\r';
            let newline = cr || ch == '\n';
            if chars == 0 || (chars == WRAP && !newline) {
                self.rows.push_back(Row {
                    start: (self.data.len() + i) as u32,
                    kind,
                });
                chars = 0;
            } else if i == 0
                && !newline
                && let Some(row) = self.rows.back_mut()
            {
                row.kind = row.kind.max(kind);
            }
            chars = if newline { 0 } else { chars + 1 };
        }
        self.tail_chars = chars;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_echo_traceback_clear_and_stream_gap() {
        let mut log = Log::default();
        assert!(log.is_empty());
        log.push(Kind::Out, "Name? ");
        log.push(Kind::Input, "Ира\n");
        log.push(Kind::Out, "Hello Ира\n");
        log.push(Kind::Err, "<exception>");
        assert_eq!(log.len(), 3);
        assert_eq!(log.line(0), (Kind::Input, "Name? Ира"));
        assert_eq!(log.line(1), (Kind::Out, "Hello Ира"));
        assert_eq!(log.line(2), (Kind::Err, "<exception>"));
        assert_eq!(log.text(), "Name? Ира\nHello Ира\n<exception>");
        log.truncate_notice();
        assert!(log.is_empty());
        assert!(log.truncated());
        assert_eq!(log.discarded(), 3);
        log.push(Kind::Info, "after gap");
        assert_eq!(log.text(), "after gap");
        assert_eq!(log.line(0), (Kind::Info, "after gap"));
        log.clear();
        assert!(!log.truncated());
        assert_eq!((log.len(), log.bytes(), log.discarded()), (0, 0, 0));
    }

    #[test]
    fn crlf_split_at_every_character_matches_one_write() {
        let full = "🦀".repeat(WRAP);
        let text = format!("\r\n{full}\r\n\n\rмаршрут\r{full}🙂");
        let mut whole = Log::default();
        whole.push(Kind::Out, &text);
        let mut split = Log::default();
        for ch in text.chars() {
            split.push(Kind::Out, ch.encode_utf8(&mut [0; 4]));
        }
        let expected = ["", &full, "", "", "маршрут", &full, "🙂"];
        for log in [&split, &whole] {
            assert_eq!(log.len(), expected.len());
            assert_eq!(log.bytes(), text.len());
            assert_eq!(log.text(), text);
            assert!(!log.truncated());
            for (i, line) in expected.iter().enumerate() {
                assert_eq!(log.line(i), (Kind::Out, *line));
            }
        }
    }

    #[test]
    fn overlong_unicode_is_trimmed_at_boundaries_without_touching_recent_output() {
        let mut log = Log::default();
        let source = format!("discard-me{} recent end", "📄".repeat(270_000));
        log.push(Kind::Out, &source);
        log.push(Kind::Err, " final warning");
        assert!(log.truncated());
        assert!((LIMIT - 4 * WRAP - 4..=LIMIT).contains(&log.bytes()));
        assert!((source + " final warning").ends_with(&log.text()));
        assert!(log.text().ends_with(" recent end final warning"));
        assert_eq!(log.line(log.len() - 1).0, Kind::Err);
        for i in 0..log.len() {
            assert!(log.line(i).1.chars().count() <= WRAP);
        }
    }

    #[test]
    fn tiny_writes_are_coalesced_and_compaction_preserves_scrolled_rows() {
        let mut log = Log::default();
        for i in 0..WRAP {
            log.push(if i % 2 == 0 { Kind::Out } else { Kind::Err }, "a");
        }
        assert_eq!(log.len(), 1);
        assert_eq!(log.line(0), (Kind::Err, "a".repeat(WRAP).as_str()));
        log.push(Kind::Out, "\n");
        let lines = "123456789\n".repeat(10_000);
        for _ in 0..25 {
            log.push(Kind::Out, &lines);
        }
        assert_eq!(log.discarded() + log.len(), 250_001);
        assert_eq!(log.len(), LIMIT / 10);
        assert_eq!(log.text(), "123456789\n".repeat(log.len()));
        let anchor = log.discarded() + log.len();
        log.push(Kind::Info, "anchor\n");
        log.push(Kind::Out, &lines);
        assert_eq!(log.line(anchor - log.discarded()), (Kind::Info, "anchor"));
    }

    #[test]
    fn fast_wrap_matches_small_writes_at_utf8_and_stream_boundaries() {
        for prefix in [0, 1, WRAP - 1, WRAP, WRAP + 1] {
            for repeats in [128, 129, 512, 8191] {
                let mut fast = Log::default();
                let mut slow = Log::default();
                for (kind, text) in [
                    (Kind::Out, "ф".repeat(prefix)),
                    (Kind::Err, "a文Б📄".repeat(repeats)),
                    (Kind::Input, "\r".into()),
                    (Kind::Out, "\nnext".into()),
                ] {
                    fast.push(kind, &text);
                    for c in text.chars() {
                        slow.push(kind, c.encode_utf8(&mut [0; 4]));
                    }
                }
                assert_eq!(fast.text(), slow.text());
                assert_eq!(fast.len(), slow.len());
                for i in 0..fast.len() {
                    assert_eq!(fast.line(i), slow.line(i));
                }
            }
        }
    }

    #[test]
    fn ascii_batches_match_scalar_rows_including_newlines_at_wrap_and_stream_boundaries() {
        for prefix in [0, 1, WRAP - 1, WRAP, WRAP + 1] {
            for length in [0, 1, WRAP - 1, WRAP, WRAP + 1, 2 * WRAP + 1] {
                let mut fast = Log::default();
                let mut slow = Log::default();
                for (kind, chunk) in [
                    (Kind::Out, "я".repeat(prefix)),
                    (
                        Kind::Err,
                        format!("{}\n", "a".repeat(length)).repeat(9) + "tail",
                    ),
                    (Kind::Info, "\n".repeat(900)),
                    (Kind::Input, "a".repeat(WRAP + 1) + "\r"),
                    (Kind::Out, "\n".to_owned() + &"line\n".repeat(500)),
                ] {
                    fast.push(kind, &chunk);
                    for c in chunk.chars() {
                        slow.push(kind, c.encode_utf8(&mut [0; 4]));
                    }
                    assert_eq!(fast.tail_chars, slow.tail_chars);
                    assert_eq!(fast.len(), slow.len());
                    for i in 0..fast.len() {
                        assert_eq!(fast.line(i), slow.line(i));
                    }
                }
            }
        }
    }

    #[test]
    fn bulk_eviction_matches_first_row_at_or_after_cut() {
        let mut log = Log::default();
        for i in 0..110 {
            let text = if i % 2 == 0 {
                "⚙️\n\r\n".repeat(9000)
            } else {
                "record\n".repeat(3000)
            };
            let cut = (log.bytes() + text.len()).saturating_sub(LIMIT) + log.start(0);
            let discard = log
                .rows
                .iter()
                .take_while(|r| (r.start as usize) < cut)
                .count();
            let discarded = log.discarded() + discard;
            let mut retained = log.data[log.start(discard)..].to_owned();
            retained.push_str(&text);
            log.push(Kind::Out, &text);
            assert_eq!(log.discarded(), discarded);
            assert_eq!(log.text(), retained);
        }
    }

    #[test]
    fn blank_lines_need_no_per_line_strings() {
        let mut log = Log::default();
        log.push(Kind::Out, &"\n".repeat(LIMIT));
        assert_eq!(log.len(), LIMIT);
        log.push(Kind::Input, "abc");
        assert_eq!(log.discarded(), 3);
        assert_eq!(log.bytes(), LIMIT);
        assert_eq!(log.line(0), (Kind::Out, ""));
        assert_eq!(log.line(log.len() - 1), (Kind::Input, "abc"));
    }
}
