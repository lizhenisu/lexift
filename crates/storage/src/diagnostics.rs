//! Privacy boundary for bounded local fault reports. The writer accepts only
//! aggregate counters and a closed set of events, never paths, text or errors.
use std::fmt::Write as _;

// UTC day modulo five. No wall-clock timestamps or locale in a row.
pub const SLOTS: [&str; 5] = [
    "diagnostics-0.log",
    "diagnostics-1.log",
    "diagnostics-2.log",
    "diagnostics-3.log",
    "diagnostics-4.log",
];
pub const LIMIT: usize = 16 * 1024;
const MAX_ROWS: usize = 256;
const MAGIC: &str = "LexiftNext/v1 day=";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Startup,
    Shell,
    Dispatch,
    Preferences,
    Panic,
    Exit,
}

impl Event {
    const ALL: [Self; 6] = [
        Self::Startup,
        Self::Shell,
        Self::Dispatch,
        Self::Preferences,
        Self::Panic,
        Self::Exit,
    ];
    const fn code(self) -> &'static str {
        match self {
            Self::Startup => "startup",
            Self::Shell => "shell",
            Self::Dispatch => "dispatch",
            Self::Preferences => "preferences",
            Self::Panic => "panic",
            Self::Exit => "exit",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Report {
    pub event: Event,
    pub uptime_ms: u32,
    pub handled: u32,
    pub failures: u32,
    pub skipped: u32,
}

fn day_index(day: u32) -> usize {
    (day % SLOTS.len() as u32) as usize
}

pub fn file(day: u32) -> &'static str {
    SLOTS[day_index(day)]
}

fn unsigned(s: &str) -> Option<u32> {
    if s.is_empty()
        || s.len() > 10
        || (s.starts_with('0') && s.len() > 1)
        || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    s.parse().ok()
}

fn parse<'a>(filename: &str, bytes: &'a [u8]) -> Option<(u32, &'a str, usize)> {
    if bytes.len() > LIMIT || !bytes.ends_with(b"\n") {
        return None;
    }
    let (date, rows) = std::str::from_utf8(bytes)
        .ok()?
        .strip_prefix(MAGIC)?
        .split_once('\n')?;
    let day = unsigned(date)?;
    if file(day) != filename {
        return None;
    }
    let mut count = 0;
    for line in rows.split_terminator('\n') {
        count += 1;
        let mut fields = line.split(' ');
        unsigned(fields.next()?)?;
        let code = fields.next()?;
        if count > MAX_ROWS || !Event::ALL.iter().any(|e| e.code() == code) {
            return None;
        }
        for _ in 0..3 {
            unsigned(fields.next()?)?;
        }
        if fields.next().is_some() {
            return None;
        }
    }
    (count != 0).then_some((day, rows, count))
}

/// Uninstall may retire only complete, recognized records in the correct slot.
pub fn recognizes(filename: &str, bytes: &[u8]) -> bool {
    parse(filename, bytes).is_some()
}

/// Return the complete replacement. Refuse an unrelated file or clock rollback.
pub fn append(day: u32, prior: Option<&[u8]>, report: Report) -> Option<Vec<u8>> {
    let mut next = format!("{MAGIC}{day}\n");
    if let Some(bytes) = prior {
        let (before, rows, n) = parse(file(day), bytes)?;
        if before > day {
            return None;
        }
        if before == day {
            next.push_str(if n == MAX_ROWS {
                rows.split_once('\n')?.1
            } else {
                rows
            });
        }
    }
    writeln!(
        &mut next,
        "{} {} {} {} {}",
        report.uptime_ms,
        report.event.code(),
        report.handled,
        report.failures,
        report.skipped
    )
    .ok()?;
    (next.len() <= LIMIT).then(|| next.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: Report = Report {
        event: Event::Preferences,
        uptime_ms: u32::MAX,
        handled: u32::MAX,
        failures: u32::MAX,
        skipped: u32::MAX,
    };

    #[test]
    fn five_slots_and_a_bounded_daily_tail() {
        let mut slots: [Option<Vec<u8>>; 5] = std::array::from_fn(|_| None);
        for day in 1..=20 {
            let i = day_index(day);
            let mut row = append(day, slots[i].as_deref(), RECORD).unwrap();
            assert_eq!(parse(file(day), &row).unwrap().2, 1);
            if day == 20 {
                for _ in 0..300 {
                    row = append(day, Some(&row), RECORD).unwrap();
                }
                assert_eq!(parse(file(day), &row).unwrap().2, MAX_ROWS);
                assert!(row.len() < LIMIT);
            }
            slots[i] = Some(row);
        }
        for day in 16..=20 {
            let bytes = slots[day_index(day)].as_deref().unwrap();
            assert_eq!(parse(file(day), bytes).unwrap().0, day);
            assert!(append(day - 5, Some(bytes), RECORD).is_none());
            assert!(!recognizes(file(day + 1), bytes));
        }
    }

    #[test]
    fn reject_foreign_or_truncated_reports_and_untyped_payloads() {
        for tail in [
            "",
            "0 panic 1 2 3",
            "0 panic 1 2 3\n\n",
            "0 private 1 2 3\n",
            "0 panic 1 2 3 extra\n",
            "0 panic 1 2 3\r\n",
            "0 panic +3 0 0\n",
            "000 panic 1 2 3\n",
            "0 panic 1 0 4294967296\n",
        ] {
            let bytes = format!("{MAGIC}21\n{tail}");
            assert!(!recognizes(file(21), bytes.as_bytes()));
            assert!(append(21, Some(bytes.as_bytes()), RECORD).is_none());
        }
        assert!(!recognizes(file(21), b"other"));
        assert!(!recognizes(file(21), &vec![b'a'; LIMIT + 1]));
        for event in Event::ALL {
            let record = append(21, None, Report { event, ..RECORD }).unwrap();
            assert!(recognizes(file(21), &record));
        }
    }
}
