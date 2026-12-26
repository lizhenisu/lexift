//! In-memory identification for explicit profile removal. Do not open a
//! connection, replay a journal or evaluate schema SQL in the uninstaller.
//! Only the single UTF-8 schema row written by this version is recognized.
//! https://www.sqlite.org/fileformat2.html
use super::{CREATE_TABLE, VERSION};

const TABLE_NAME: &[u8] = b"recent_commands";

/// The two variable-length fields in this fixed record both occupy two bytes.
const fn two_bytes(value: usize) -> [u8; 2] {
    assert!(value >= 128 && value < 16384);
    [0x80 | (value >> 7) as u8, (value & 0x7f) as u8]
}

fn schema_cell(cell: &[u8]) -> bool {
    // sqlite_schema(type, name, tbl_name, rootpage, sql). Its only row has
    // rowid 1. The WITHOUT ROWID primary key shares the table root on page 2.
    const SQL: [u8; 2] = two_bytes(13 + CREATE_TABLE.len() * 2);
    const NAME: u8 = (13 + TABLE_NAME.len() * 2) as u8;
    const HEADER: [u8; 7] = [7, 23, NAME, NAME, 1, SQL[0], SQL[1]];
    const PAYLOAD: [u8; 2] =
        two_bytes(HEADER.len() + 5 + TABLE_NAME.len() * 2 + 1 + CREATE_TABLE.len());
    let mut row = cell;
    for field in [
        &PAYLOAD[..],
        &[1],
        &HEADER,
        b"table",
        TABLE_NAME,
        TABLE_NAME,
        &[2],
        CREATE_TABLE.as_bytes(),
    ] {
        let Some(rest) = row.strip_prefix(field) else {
            return false;
        };
        row = rest;
    }
    row.is_empty()
}

fn schema_page(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 110
        || !bytes.starts_with(b"SQLite format 3\0")
        || !matches!(&bytes[18..20], [1, 1] | [2, 2])
        || bytes[20..24] != [0, 64, 32, 32]
        || bytes[44..48] != 4u32.to_be_bytes()
        || bytes[56..60] != 1u32.to_be_bytes()
        || bytes[60..64] != (VERSION as u32).to_be_bytes()
        || bytes[68..92] != [0; 24]
        || bytes[24..28] != bytes[92..96]
    {
        return None;
    }
    let size = match u16::from_be_bytes([bytes[16], bytes[17]]) {
        1 => 65_536,
        n if n >= 512 && n.is_power_of_two() => usize::from(n),
        _ => return None,
    };
    // One leaf table cell, no freeblock chain or fragments, and a live
    // pointer at the content boundary. Never search unused space for SQL.
    let page = bytes.get(..size)?;
    if page[100..105] != [0x0d, 0, 0, 0, 1] || page[107] != 0 || page[105..107] != page[108..110] {
        return None;
    }
    let start = usize::from(u16::from_be_bytes([page[108], page[109]]));
    (start >= 110 && schema_cell(page.get(start..)?)).then_some(size)
}

/// A recognized, single-table v1 command database. This only establishes
/// ownership for a requested uninstall. It does not replace integrity_check.
#[derive(Clone, Copy, Debug)]
pub struct RecentDatabase {
    page_size: usize,
    wal: bool,
}

impl RecentDatabase {
    /// Inspect at most the first 64 KiB and the size from the same pinned file.
    pub fn identify(prefix: &[u8], file_len: u64) -> Option<Self> {
        let page_size = schema_page(prefix)?;
        let pages = u64::from(u32::from_be_bytes(prefix[28..32].try_into().ok()?));
        (pages >= 2 && pages * page_size as u64 == file_len).then_some(Self {
            page_size,
            wal: prefix[18] == 2,
        })
    }

    pub const fn uses_wal(self) -> bool {
        self.wal
    }

    /// The ordinary store closes after each action. A retained WAL must match
    /// this database, including any newer schema page not checkpointed yet.
    pub fn recognizes_wal(self, bytes: &[u8]) -> bool {
        if !self.wal
            || bytes.len() < 32
            || bytes[4..8] != 3_007_000u32.to_be_bytes()
            || bytes[8..12] != (self.page_size as u32).to_be_bytes()
        {
            return false;
        }
        let word = match &bytes[..4] {
            [0x37, 0x7f, 0x06, 0x82] => u32::from_le_bytes as fn([u8; 4]) -> u32,
            [0x37, 0x7f, 0x06, 0x83] => u32::from_be_bytes,
            _ => return false,
        };
        let advance = |(mut a, mut b): (u32, u32), data: &[u8]| {
            for &[a0, a1, a2, a3, b0, b1, b2, b3] in data.as_chunks::<8>().0 {
                a = a.wrapping_add(word([a0, a1, a2, a3])).wrapping_add(b);
                b = b.wrapping_add(word([b0, b1, b2, b3])).wrapping_add(a);
            }
            (a, b)
        };
        let matches = |(a, b): (u32, u32), stored: &[u8]| {
            a.to_be_bytes() == stored[..4] && b.to_be_bytes() == stored[4..]
        };
        let mut checksum = advance((0, 0), &bytes[..24]);
        if !matches(checksum, &bytes[24..32]) {
            return false;
        }
        let frames = bytes[32..].chunks_exact(24 + self.page_size);
        if !frames.remainder().is_empty() {
            return false;
        }
        for frame in frames {
            let body = &frame[24..];
            if frame[8..16] != bytes[16..24] || frame[..4] == [0; 4] {
                return false;
            }
            checksum = advance(advance(checksum, &frame[..8]), body);
            if !matches(checksum, &frame[16..24]) {
                return false;
            }
            if frame[..4] == 1u32.to_be_bytes() && schema_page(body) != Some(self.page_size) {
                return false;
            }
        }
        true
    }
}
