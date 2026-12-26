//! Server snapshots use a strict, flat subset of USTAR. Never extract paths
//! from a server. A caller may publish the provisional records only on success
//! after both the tar terminator and (for VDB) the authenticated EOF.
use super::{Result, Store};
use crate::{
    legacy_history::{ENVELOPE_SIZE, SIZE, valid_id, window},
    vault,
};
use std::collections::HashSet;
use std::io::{self, Read};
use zeroize::Zeroizing;

const BAD: &str = "Резервная копия повреждена или относится к другому пространству";
const LARGE: &str = "Резервная копия превышает допустимый размер";
const MAX_FILES: usize = (1 << 20) + 4;
const MAX_TOTAL: u64 = 64 << 30;
const BLOCK: usize = 512;

type Sink<'a> = dyn FnMut(&str, &str, &[u8]) -> Result<()> + 'a;

pub(super) fn visit(
    store: &Store,
    format: &str,
    reader: &mut dyn Read,
    cancelled: &dyn Fn() -> bool,
    consume: &mut Sink<'_>,
) -> Result<()> {
    let current = store.lineage().filter(|s| valid_id(s)).ok_or(BAD)?;
    let mut input = Cancellable { reader, cancelled };
    match format {
        "tar" => tar(&mut input, current, false, consume)?,
        "vdb" => {
            let key = store.key.as_deref().ok_or(BAD)?;
            let (previous, mut records) = vault::backup::open(key, &mut input)?;
            if previous == current {
                return Err(BAD);
            }
            // The archive authenticates its old lineage. Only an authenticated
            // marker in the current graph proves this workspace superseded it.
            store.verify_backup_marker(&previous)?;
            tar(&mut records, &previous, true, consume)?;
        }
        _ => return Err(BAD),
    }
    if cancelled() {
        return Err(BAD);
    }
    Ok(())
}

struct Cancellable<'a> {
    reader: &'a mut dyn Read,
    cancelled: &'a dyn Fn() -> bool,
}

impl Read for Cancellable<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.cancelled)() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        let n = buf.len().min(64 * 1024);
        self.reader.read(&mut buf[..n])
    }
}

fn octal(field: &[u8]) -> Result<u64> {
    let s = std::str::from_utf8(field)
        .map_err(|_| BAD)?
        .trim_matches([' ', '\0']);
    if s.is_empty() || !s.bytes().all(|c| matches!(c, b'0'..=b'7')) {
        return Err(BAD);
    }
    u64::from_str_radix(s, 8).map_err(|_| BAD)
}

fn header(h: &[u8; BLOCK]) -> Result<(&str, u64)> {
    let sum = h[..148]
        .iter()
        .chain(&h[156..])
        .map(|b| u64::from(*b))
        .sum::<u64>()
        + 8 * u64::from(b' ');
    if h[156] != b'0'
        || &h[257..263] != b"ustar\0"
        || &h[263..265] != b"00"
        || h[157..257].iter().chain(&h[345..]).any(|b| *b != 0)
        || sum != octal(&h[148..156])?
    {
        return Err(BAD);
    }
    let name = std::str::from_utf8(&h[..100])
        .map_err(|_| BAD)?
        .trim_end_matches('\0');
    Ok((name, octal(&h[124..136])?))
}

fn tar(input: &mut dyn Read, lineage: &str, legacy: bool, consume: &mut Sink<'_>) -> Result<()> {
    let main = format!("main-{lineage}");
    let mut names = HashSet::new();
    let mut total = 0u64;
    let mut h = [0; BLOCK];
    let mut discard = Zeroizing::new(vec![0u8; 8192]);
    loop {
        input.read_exact(&mut h).map_err(|_| BAD)?;
        if h == [0; BLOCK] {
            input.read_exact(&mut h).map_err(|_| BAD)?;
            if h != [0; BLOCK]
                || !names.contains(&main)
                || input.read(&mut [0]).map_err(|_| BAD)? != 0
            {
                return Err(BAD);
            }
            return Ok(());
        }
        let (name, size) = header(&h)?;
        total = total.checked_add(size).ok_or(LARGE)?;
        if size > 1 << 30 || total > MAX_TOTAL || names.len() >= MAX_FILES {
            return Err(LARGE);
        }
        let metadata = matches!(name, "name" | ".protected")
            || legacy
                && name.strip_prefix(".upload-").is_some_and(|id| {
                    id.len() == 32
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                });
        let record = name
            .strip_prefix("objects-")
            .or_else(|| name.strip_prefix("revisions-"))
            .and_then(|tail| tail.strip_suffix(".json"))
            .is_some_and(valid_id);
        let receipt = !legacy && name == window::NAME;
        if (!metadata && name != main && !record && !receipt) || !names.insert(name.to_owned()) {
            return Err(BAD);
        }
        let size = size as usize;
        if metadata {
            let mut left = size;
            while left != 0 {
                let n = left.min(discard.len());
                input.read_exact(&mut discard[..n]).map_err(|_| BAD)?;
                left -= n;
            }
        } else {
            // Keep the same bound as the working-copy record verifier.
            if size > ENVELOPE_SIZE || (receipt && size > SIZE) {
                return Err(LARGE);
            }
            if size == 0 {
                return Err(BAD);
            }
            let mut data = Zeroizing::new(Vec::new());
            data.try_reserve_exact(size).map_err(|_| LARGE)?;
            data.resize(size, 0);
            input.read_exact(&mut data).map_err(|_| BAD)?;
            consume(lineage, name, &data)?;
        }
        let padding = (BLOCK - size % BLOCK) % BLOCK;
        input.read_exact(&mut h[..padding]).map_err(|_| BAD)?;
        if h[..padding].iter().any(|b| *b != 0) {
            return Err(BAD);
        }
    }
}

#[cfg(test)]
fn checksum(h: &mut [u8]) {
    h[148..156].fill(b' ');
    let sum: usize = h.iter().map(|b| *b as usize).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
}

#[cfg(test)]
pub(super) fn tar_fixture(records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (name, data) in records {
        let mut h = [0; BLOCK];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[156] = b'0';
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        checksum(&mut h);
        bytes.extend_from_slice(&h);
        bytes.extend_from_slice(data);
        bytes.resize(bytes.len().next_multiple_of(BLOCK), 0);
    }
    bytes.resize(bytes.len() + 2 * BLOCK, 0);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn archive(names: &[&str]) -> Vec<u8> {
        let records = names
            .iter()
            .map(|&name| (name, &b"{}"[..]))
            .collect::<Vec<_>>();
        tar_fixture(&records)
    }

    #[test]
    fn legacy_snapshot_excludes_staged_uploads_and_metadata() {
        let id = "c".repeat(64);
        let main = format!("main-{id}");
        let record = format!("revisions-{}.json", "b".repeat(64));
        let upload = format!(".upload-{}", "a".repeat(32));
        let data = archive(&["name", &record, &upload, ".protected", &main]);
        let mut seen = Vec::new();
        tar(
            &mut data.as_slice(),
            &id,
            true,
            &mut |source, name, bytes| {
                assert_eq!(source, id);
                assert_eq!(bytes, b"{}");
                seen.push(name.to_owned());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(seen, [record.as_str(), main.as_str()]);
        assert!(tar(&mut data.as_slice(), &id, false, &mut |_, _, _| Ok(())).is_err());
        let data = archive(&[window::NAME, &main]);
        assert!(tar(&mut data.as_slice(), &id, true, &mut |_, _, _| Ok(())).is_err());
        let duplicate = archive(&[window::NAME, window::NAME, &main]);
        assert!(tar(&mut duplicate.as_slice(), &id, false, &mut |_, _, _| Ok(())).is_err());
    }

    #[test]
    fn strict_ustar_checks_scope_headers_names_and_exact_end() {
        let id = "a".repeat(64);
        let main = format!("main-{id}");
        let parse = |mut bytes: &[u8]| tar(&mut bytes, &id, false, &mut |_, _, _| Ok(()));
        let valid = archive(&[&main]);
        parse(&valid).unwrap();
        assert!(parse(&archive(&["name"])).is_err());
        assert!(parse(&archive(&[&main, &main])).is_err());
        for name in [
            "../name",
            "objects-abc.json",
            &format!("main-{}", "b".repeat(64)),
        ] {
            assert!(parse(&archive(&[&main, name])).is_err());
        }
        for cut in [0, BLOCK, BLOCK + 1, 2 * BLOCK, 3 * BLOCK, valid.len() - 1] {
            assert!(parse(&valid[..cut]).is_err());
        }
        for offset in [100, 148, BLOCK + 3, valid.len() - 1] {
            let mut bad = valid.clone();
            bad[offset] ^= 1;
            assert!(parse(&bad).is_err());
        }
        for offset in [156, 157, 257, 264, 345] {
            let mut bad = valid.clone();
            bad[offset] = b'2';
            checksum(&mut bad[..BLOCK]);
            assert!(parse(&bad).is_err());
        }
        let mut large = valid.clone();
        large[124..136].copy_from_slice(format!("{:011o}\0", ENVELOPE_SIZE + 1).as_bytes());
        checksum(&mut large[..BLOCK]);
        assert_eq!(parse(&large), Err(LARGE));
        let mut trailing = valid;
        trailing.push(0);
        assert!(parse(&trailing).is_err());
    }

    #[test]
    fn cancellation_after_last_record_still_fails_restore() {
        let id = "d".repeat(64);
        let data = archive(&[&format!("main-{id}")]);
        let stop = Cell::new(false);
        let mut input = Cancellable {
            reader: &mut data.as_slice(),
            cancelled: &|| stop.get(),
        };
        assert!(
            tar(&mut input, &id, false, &mut |_, _, _| {
                stop.set(true);
                Ok(())
            })
            .is_err()
        );
        assert!(stop.get());
    }
}
