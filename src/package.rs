//! Read-only index for a verified subset of the uncompressed Wallpaper Engine PKGV container.
//! Layout facts: docs/package-format.md. No extraction, filesystem or script execution.
use std::io::{self, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageVersion {
    V0001,
    V0002,
    V0007,
    V0008,
    V0020,
}

/// Resource grants supplied by the caller. Limits apply to metadata only;
/// payload bytes are never allocated by the index reader.
#[derive(Clone, Copy, Debug)]
pub struct IndexBudget {
    pub entries: usize,
    /// Maximum raw UTF-8 bytes in a single entry name.
    pub path_bytes: usize,
    pub index_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageError {
    InvalidHeader,
    UnsupportedVersion,
    BudgetExhausted,
    Truncated,
    Read,
    AllocationFailed,
    InvalidPath,
    DuplicatePath,
    InvalidSpan,
    OverlappingPayloads,
}
impl std::fmt::Display for PackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PackageError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetSpan {
    /// Absolute byte offset into the immutable archive source.
    pub offset: u64,
    pub length: u64,
}
#[derive(Debug)]
pub struct Entry {
    path: String,
    span: AssetSpan,
}
impl Entry {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn span(&self) -> AssetSpan {
        self.span
    }
}

/// Verified metadata for one host-authorized immutable source.
/// The host must bind this index to that same source and actual length.
#[derive(Debug)]
pub struct PackageIndex {
    version: PackageVersion,
    entries: Vec<Entry>,
    payload_offset: u64,
    archive_len: u64,
}
impl PackageIndex {
    /// Read only the header/index from a supplied reader at archive byte 0.
    /// For a well-formed index no payload is read. A malformed table may present
    /// arbitrary bytes as metadata, bounded by the index grant. archive_len must be the
    /// actual length of the same immutable source, established by the host.
    pub fn read(
        reader: impl Read,
        archive_len: u64,
        budget: IndexBudget,
    ) -> Result<Self, PackageError> {
        let mut input = HeaderReader {
            reader,
            consumed: 0,
            archive_len,
            budget: budget.index_bytes,
        };
        if input.word()? != 8 {
            return Err(PackageError::InvalidHeader);
        }
        let mut tag = [0; 8];
        input.take(&mut tag)?;
        if &tag[..4] != b"PKGV" || !tag[4..].iter().all(u8::is_ascii_digit) {
            return Err(PackageError::InvalidHeader);
        }
        let version = match &tag[4..] {
            b"0001" => PackageVersion::V0001,
            b"0002" => PackageVersion::V0002,
            b"0007" => PackageVersion::V0007,
            b"0008" => PackageVersion::V0008,
            b"0020" => PackageVersion::V0020,
            _ => return Err(PackageError::UnsupportedVersion),
        };
        let count = input.word()? as usize;
        if count > budget.entries {
            return Err(PackageError::BudgetExhausted);
        }
        // Each table record has at least three u32 fields. Validate path separately.
        let minimum = (count as u64)
            .checked_mul(12)
            .ok_or(PackageError::BudgetExhausted)?;
        input.check(minimum)?;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(count)
            .map_err(|_| PackageError::AllocationFailed)?;
        for _ in 0..count {
            let n = input.word()? as usize;
            if n == 0 {
                return Err(PackageError::InvalidPath);
            }
            if n > budget.path_bytes {
                return Err(PackageError::BudgetExhausted);
            }
            input.check(n as u64 + 8)?;
            let mut path = Vec::new();
            path.try_reserve_exact(n)
                .map_err(|_| PackageError::AllocationFailed)?;
            path.resize(n, 0);
            input.take(&mut path)?;
            let path = String::from_utf8(path).map_err(|_| PackageError::InvalidPath)?;
            if !safe_path(&path) {
                return Err(PackageError::InvalidPath);
            }
            let offset = u64::from(input.word()?);
            let length = u64::from(input.word()?);
            entries.push(Entry {
                path,
                span: AssetSpan { offset, length },
            });
        }
        let payload_offset = input.consumed;
        for e in &mut entries {
            e.span.offset = payload_offset
                .checked_add(e.span.offset)
                .ok_or(PackageError::InvalidSpan)?;
            let end = e
                .span
                .offset
                .checked_add(e.span.length)
                .ok_or(PackageError::InvalidSpan)?;
            if end > archive_len {
                return Err(PackageError::InvalidSpan);
            }
        }
        // The archive exposes only disjoint nonempty byte ranges. Empty entries
        // occupy no bytes and are allowed even at the end of the payload.
        entries.sort_unstable_by_key(|e| e.span.offset);
        let mut previous_end = payload_offset;
        for e in &entries {
            if e.span.length == 0 {
                continue;
            }
            if e.span.offset < previous_end {
                return Err(PackageError::OverlappingPayloads);
            }
            previous_end = e.span.offset + e.span.length; // already checked above
        }
        // Avoid ambiguous ASCII case aliases (Windows consumers are common).
        // No Unicode case-folding or normalization; lookup uses exact UTF-8 names.
        entries.sort_unstable_by(|a, b| {
            a.path
                .bytes()
                .map(|x| x.to_ascii_lowercase())
                .cmp(b.path.bytes().map(|x| x.to_ascii_lowercase()))
        });
        if entries
            .windows(2)
            .any(|pair| pair[0].path.eq_ignore_ascii_case(&pair[1].path))
        {
            return Err(PackageError::DuplicatePath);
        }
        entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            version,
            entries,
            payload_offset,
            archive_len,
        })
    }
    pub fn version(&self) -> PackageVersion {
        self.version
    }
    pub fn payload_offset(&self) -> u64 {
        self.payload_offset
    }
    pub fn archive_len(&self) -> u64 {
        self.archive_len
    }
    /// Sorted by exact name, not extraction order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn entry(&self, path: &str) -> Option<&Entry> {
        self.entries
            .binary_search_by(|e| e.path.as_str().cmp(path))
            .ok()
            .map(|i| &self.entries[i])
    }
}

struct HeaderReader<R> {
    reader: R,
    consumed: u64,
    archive_len: u64,
    budget: u64,
}
impl<R: Read> HeaderReader<R> {
    fn check(&self, n: u64) -> Result<u64, PackageError> {
        let end = self
            .consumed
            .checked_add(n)
            .ok_or(PackageError::BudgetExhausted)?;
        if end > self.budget {
            return Err(PackageError::BudgetExhausted);
        }
        if end > self.archive_len {
            return Err(PackageError::Truncated);
        }
        Ok(end)
    }
    fn take(&mut self, buf: &mut [u8]) -> Result<(), PackageError> {
        let end = self.check(buf.len() as u64)?;
        self.reader.read_exact(buf).map_err(|e| {
            if e.kind() == io::ErrorKind::UnexpectedEof {
                PackageError::Truncated
            } else {
                PackageError::Read
            }
        })?;
        self.consumed = end;
        Ok(())
    }
    fn word(&mut self) -> Result<u32, PackageError> {
        let mut b = [0; 4];
        self.take(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }
}
pub(crate) fn safe_path(path: &str) -> bool {
    !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|part| {
            !part.is_empty() && part != "." && part != ".." && !part.ends_with(['.', ' '])
        })
}

/// Borrowed view over one caller-supplied complete immutable archive. Entries
/// return the original payload bytes directly, without decoding or copying.
#[derive(Debug)]
pub struct Package<'a> {
    bytes: &'a [u8],
    index: PackageIndex,
}
impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8], budget: IndexBudget) -> Result<Self, PackageError> {
        let index = PackageIndex::read(bytes, bytes.len() as u64, budget)?;
        Ok(Self { bytes, index })
    }
    pub fn index(&self) -> &PackageIndex {
        &self.index
    }
    pub fn asset(&self, path: &str) -> Option<&'a [u8]> {
        let span = self.index.entry(path)?.span;
        let start = usize::try_from(span.offset).ok()?;
        let end = usize::try_from(span.offset.checked_add(span.length)?).ok()?;
        self.bytes.get(start..end)
    }
}
