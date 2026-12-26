//! v1/delta is an alternate encoding of one immutable, plaintext revision.
//! Both content hashes are followed by bounded COPY and ADD commands. Ranges
//! always point into the verified base, never into partially reconstructed data.
use super::*;
use std::collections::HashMap;

const MAX_SIZE: usize = 4 << 20;
const MAX_WIRE: usize = 256 << 10;
const MAX_OPS: usize = 256;
const COPY: u8 = 0;
const ADD: u8 = 1;
const BLOCK: usize = 128;
type Bytes = Zeroizing<Vec<u8>>;

pub(in crate::sync_server) fn eligible(len: usize) -> bool {
    (4096..=MAX_SIZE).contains(&len)
}

fn encode(base: &[u8], target: &[u8]) -> Option<Bytes> {
    if !eligible(base.len()) || !eligible(target.len()) {
        return None;
    }
    let limit = MAX_WIRE.min((target.len() - 1) / 2);
    let mut patch = Zeroizing::new(Vec::with_capacity(limit));
    patch.extend_from_slice(&Sha256::digest(base));
    patch.extend_from_slice(&Sha256::digest(target));
    // Fixed anchors in the base, sliding matches in the target. An inserted
    // parent or a resized note list need not align to a block boundary.
    let mut anchors = HashMap::with_capacity(base.len() / BLOCK);
    for (i, block) in base.chunks_exact(BLOCK).enumerate() {
        anchors.entry(block).or_insert(i * BLOCK);
    }
    let mut commands = 0;
    let mut literal = 0;
    let mut pos = 0;
    while pos + BLOCK <= target.len() {
        if commands == MAX_OPS || pos - literal > limit {
            return None;
        }
        let Some(&offset) = anchors.get(&target[pos..pos + BLOCK]) else {
            pos += 1;
            continue;
        };
        let mut begin = pos;
        let mut start = offset;
        while begin > literal && start > 0 && target[begin - 1] == base[start - 1] {
            begin -= 1;
            start -= 1;
        }
        if begin > literal {
            if patch.len() + 5 + begin - literal > limit {
                return None;
            }
            patch.push(ADD);
            patch.extend_from_slice(&((begin - literal) as u32).to_be_bytes());
            patch.extend_from_slice(&target[literal..begin]);
            commands += 1;
        }
        pos += BLOCK;
        while pos < target.len() && base.get(start + pos - begin) == Some(&target[pos]) {
            pos += 1;
        }
        if commands == MAX_OPS || patch.len() + 9 > limit {
            return None;
        }
        patch.push(COPY);
        patch.extend_from_slice(&(start as u32).to_be_bytes());
        patch.extend_from_slice(&((pos - begin) as u32).to_be_bytes());
        commands += 1;
        literal = pos;
    }
    if literal < target.len() {
        let tail = &target[literal..];
        if commands == MAX_OPS || patch.len() + 5 + tail.len() > limit {
            return None;
        }
        patch.push(ADD);
        patch.extend_from_slice(&(tail.len() as u32).to_be_bytes());
        patch.extend_from_slice(tail);
    }
    Some(patch)
}

fn number(bytes: &mut &[u8]) -> Result<usize, Error> {
    let (n, rest) = bytes.split_first_chunk::<4>().ok_or(Error::Protocol)?;
    *bytes = rest;
    Ok(u32::from_be_bytes(*n) as usize)
}

fn decode(base: &[u8], patch: &[u8], expected: &str) -> Result<Bytes, Error> {
    if !eligible(base.len()) || !(65..=MAX_WIRE).contains(&patch.len()) || !valid_id(expected) {
        return Err(Error::Protocol);
    }
    if Sha256::digest(base).as_slice() != &patch[..32] {
        return Err(Error::Corrupt);
    }
    let mut bytes = &patch[64..];
    let mut result = Zeroizing::new(Vec::with_capacity(MAX_SIZE));
    for _ in 0..MAX_OPS {
        let Some((&op, rest)) = bytes.split_first() else {
            break;
        };
        bytes = rest;
        let offset = match op {
            COPY => Some(number(&mut bytes)?),
            ADD => None,
            _ => return Err(Error::Protocol),
        };
        let len = number(&mut bytes)?;
        if len == 0 || len > MAX_SIZE - result.len() {
            return Err(Error::Protocol);
        }
        let chunk = if let Some(offset) = offset {
            base.get(offset..)
                .and_then(|b| b.get(..len))
                .ok_or(Error::Protocol)?
        } else {
            let (literal, rest) = bytes.split_at_checked(len).ok_or(Error::Protocol)?;
            bytes = rest;
            literal
        };
        result.extend_from_slice(chunk);
    }
    if !bytes.is_empty() || !eligible(result.len()) || patch.len() * 2 >= result.len() {
        return Err(Error::Protocol);
    }
    if Sha256::digest(&result).as_slice() != &patch[32..64] || !digest_matches(&result, expected) {
        return Err(Error::Corrupt);
    }
    Ok(result)
}

fn revision_pair<'a>(target: &'a str, base: &str) -> Result<&'a str, Error> {
    let lineage = record_lineage(target)?;
    if target == base
        || !target.contains("/revisions/")
        || !base.contains("/revisions/")
        || record_lineage(base)? != lineage
    {
        return Err(Error::Protocol);
    }
    Ok(lineage)
}

impl Remote {
    fn delta_response(
        &self,
        reply: ureq::http::Response<ureq::Body>,
        put: bool,
    ) -> Result<Option<Bytes>, Error> {
        match reply.status().as_u16() {
            // Unsupported, stale base or patch not economical. Fall back
            // only to a fully verified /file request with the same grant.
            404 | 405 | 412 | 413 | 501 => return Ok(None),
            status @ (200 | 204) => {
                if (status == 204) != put || one(reply.headers(), "X-Videron-Delta") != Some("1") {
                    return Err(Error::Protocol);
                }
            }
            _ => {}
        }
        self.response(reply, put, if put { 0 } else { MAX_WIRE })
            .map(Some)
    }

    pub(in crate::sync_server) fn upload_delta(
        &self,
        path: &str,
        data: &[u8],
        name: &str,
        base: &[u8],
    ) -> Result<Option<u64>, Error> {
        let lineage = revision_pair(path, name)?;
        let Some(patch) = encode(base, data) else {
            return Ok(None);
        };
        let req = self
            .channel
            .client
            .put(format!("{}delta", self.prefix))
            .query("path", path)
            .query("base", name);
        let reply = self
            .authorize(req)?
            .header("If-None-Match", "*")
            .header("X-Videron-Lineage", lineage)
            .content_type("application/octet-stream")
            .send(patch.as_slice())
            .map_err(|err| self.channel.failure(err))?;
        Ok(self
            .delta_response(reply, true)?
            .map(|_| patch.len() as u64))
    }

    pub(in crate::sync_server) fn download_delta(
        &self,
        path: &str,
        expected: &str,
        name: &str,
        base: &[u8],
    ) -> Result<Option<(Bytes, u64)>, Error> {
        let lineage = revision_pair(path, name)?;
        let build = || {
            self.authorize(
                self.channel
                    .client
                    .get(format!("{}delta", self.prefix))
                    .query("path", path)
                    .query("base", name)
                    .header("X-Videron-Lineage", lineage),
            )
        };
        let mut reply = build()?.call();
        if matches!(&reply, Err(ureq::Error::Io(e)) if disconnected(e.kind())) {
            reply = build()?
                .config()
                .max_idle_age(Duration::ZERO)
                .build()
                .call();
        }
        let Some(patch) =
            self.delta_response(reply.map_err(|err| self.channel.failure(err))?, false)?
        else {
            return Ok(None);
        };
        let output = decode(base, &patch, expected)?;
        Ok(Some((output, patch.len() as u64)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(data: &[u8]) -> String {
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn manifest(n: usize, parent: Option<&str>, edited: Option<usize>) -> Vec<u8> {
        let ids = (0..n).map(|i| hash(&i.to_be_bytes())).collect::<Vec<_>>();
        let mut ids = ids;
        if let Some(i) = edited {
            ids[i] = hash(b"renamed");
        }
        let parent = parent.map(|id| vec![id]);
        serde_json::to_vec(&serde_json::json!({
            "parents":parent,"values":{},"lists":{"notes":ids}
        }))
        .unwrap()
    }

    #[test]
    fn ten_thousand_notes_one_rename_and_an_extra_parent() {
        let initial = manifest(10000, None, None);
        let target = manifest(10000, Some(&hash(&initial)), Some(5678));
        let patch = encode(&initial, &target).unwrap();
        assert!(target.len() > 670000 && patch.len() < 384);
        assert_eq!(
            decode(&initial, &patch, &hash(&target)).unwrap().as_slice(),
            target
        );
        eprintln!(
            "single changed note, revision {} bytes, patch {} bytes",
            target.len(),
            patch.len()
        );
        let next = manifest(10000, Some(&hash(&target)), Some(5679));
        let next_patch = encode(&target, &next).unwrap();
        assert_eq!(
            decode(&target, &next_patch, &hash(&next))
                .unwrap()
                .as_slice(),
            next
        );
    }

    #[test]
    fn refuses_bad_hashes_ranges_tags_and_resource_overruns() {
        let base = manifest(100, None, None);
        let target = manifest(100, Some(&hash(&base)), Some(2));
        let expected = hash(&target);
        let patch = encode(&base, &target).unwrap();
        assert_eq!(decode(&base, &patch, &hash(b"wrong")), Err(Error::Corrupt));
        for n in [0, 32] {
            let mut bad = patch.clone();
            bad[n] ^= 1;
            assert_eq!(decode(&base, &bad, &expected), Err(Error::Corrupt));
        }
        for n in [0, 1, 63, 64, 65, patch.len() - 1] {
            assert!(decode(&base, &patch[..n], &expected).is_err());
        }
        for cmd in [
            vec![0, 255, 255, 255, 255, 0, 0, 0, 1],
            vec![1, 0, 0, 0, 0],
            vec![2, 0, 0, 0, 1, 1],
            vec![1, 255, 255, 255, 255],
            [0, 0, 0, 0, 0, 0, 0, 0, 1].repeat(MAX_OPS + 1),
            vec![0; MAX_WIRE],
        ] {
            let bad = [&patch[..64], &cmd].concat();
            assert_eq!(decode(&base, &bad, &expected), Err(Error::Protocol));
        }
        assert!(encode(&base, &[1; 128]).is_none());
        assert!(encode(&base, &[0; 6000]).is_none());
        assert!(encode(&base, &vec![0; MAX_SIZE + 1]).is_none());
    }
}
