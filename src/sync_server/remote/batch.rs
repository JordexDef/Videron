//! Bounded immutable-record transfer. The signed-in project's index opts in.
//! A denied or interrupted write never becomes an automatic retry.
use super::*;

pub(in crate::sync_server) const RECORDS: usize = 128;
pub(in crate::sync_server) const BYTES: usize = 4 << 20;
type Bytes = Zeroizing<Vec<u8>>;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Done,
    Split,
    Singles,
}

// Only an explicit size refusal or a missing route may change transport.
// Split all the way down to /file for large attachments. Never split the bytes
// of one logical record or rely on gaps in the response to infer success.
fn transfer<T>(items: &[T], run: &mut impl FnMut(&[T]) -> Result<Step>) -> Result<()> {
    if items.is_empty() || items.len() > RECORDS {
        return Err(Error::Protocol);
    }
    match run(items)? {
        Step::Done => Ok(()),
        _ if items.len() == 1 => Err(Error::Protocol),
        Step::Split => {
            let (left, right) = items.split_at(items.len() / 2);
            transfer(left, run)?;
            transfer(right, run)
        }
        Step::Singles => items.chunks(1).try_for_each(|one| transfer(one, run)),
    }
}

fn unpack<'a>(mut data: &'a [u8], records: &[(&String, &String)]) -> Result<Vec<&'a [u8]>> {
    let mut verified = Vec::with_capacity(records.len());
    for (_, digest) in records {
        let (prefix, rest) = data.split_first_chunk::<4>().ok_or(Error::Protocol)?;
        let len = u32::from_be_bytes(*prefix) as usize;
        let (bytes, tail) = rest.split_at_checked(len).ok_or(Error::Protocol)?;
        if len == 0 || !digest_matches(bytes, digest) {
            return Err(Error::Corrupt);
        }
        verified.push(bytes);
        data = tail;
    }
    if !data.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(verified)
}

fn pack(files: &[(&str, Bytes)]) -> Result<Bytes> {
    let size = files
        .iter()
        .map(|(p, b)| 8 + p.len() + b.len())
        .sum::<usize>();
    if size > BYTES {
        return Err(Error::Local);
    }
    let mut data = Zeroizing::new(Vec::with_capacity(size));
    for (path, body) in files {
        if body.is_empty() {
            return Err(Error::Local);
        }
        for field in [path.as_bytes(), body.as_slice()] {
            data.extend_from_slice(&(field.len() as u32).to_be_bytes());
            data.extend_from_slice(field);
        }
    }
    Ok(data)
}

fn lineage<'a>(mut paths: impl Iterator<Item = &'a str>) -> Result<&'a str> {
    let first = record_lineage(paths.next().ok_or(Error::Protocol)?)?;
    for path in paths {
        if record_lineage(path)? != first {
            return Err(Error::Protocol);
        }
    }
    Ok(first)
}

impl Remote {
    fn batch_response(
        &self,
        reply: ureq::http::Response<ureq::Body>,
        put: bool,
        accept: impl FnOnce(&[u8]) -> Result<()>,
    ) -> Result<Step> {
        match reply.status().as_u16() {
            404 | 405 | 501 => return Ok(Step::Singles),
            413 => return Ok(Step::Split),
            200 if one(reply.headers(), "X-Videron-Batch") != Some("1") => {
                return Err(Error::Protocol);
            }
            204 => return Err(Error::Protocol),
            _ => {}
        }
        let bytes = self.response(reply, put, if put { RECORDS } else { BYTES })?;
        accept(&bytes)?;
        Ok(Step::Done)
    }

    pub(in crate::sync_server) fn download_group(
        &self,
        records: &[(&String, &String)],
        check: impl Fn() -> Result<()>,
        mut install: impl FnMut(&str, &[u8]) -> Result<()>,
    ) -> Result<()> {
        transfer(records, &mut |part| {
            check()?;
            if let [(path, digest)] = part {
                let bytes = self.download(path, digest)?;
                check()?;
                install(path, &bytes)?;
                return Ok(Step::Done);
            }
            let paths: Vec<_> = part.iter().map(|(path, _)| path.as_str()).collect();
            let lineage = lineage(paths.iter().copied())?;
            let body = serde_json::to_vec(&serde_json::json!({"paths": paths}))
                .map_err(|_| Error::Local)?;
            let build = || {
                self.authorize(
                    self.channel
                        .client
                        .post(format!("{}batch", self.prefix))
                        .header("X-Videron-Lineage", lineage)
                        .content_type("application/json"),
                )
            };
            // This POST is read-only. Match the single-file GET's stale-socket retry.
            let mut reply = build()?.send(body.as_slice());
            if matches!(&reply, Err(ureq::Error::Io(e)) if disconnected(e.kind())) {
                check()?;
                reply = build()?
                    .config()
                    .max_idle_age(Duration::ZERO)
                    .build()
                    .send(body.as_slice());
            }
            self.batch_response(
                reply.map_err(|err| self.channel.failure(err))?,
                false,
                |bytes| {
                    // Check the whole framing and every index digest before writing the first file.
                    let verified = unpack(bytes, part)?;
                    for ((path, _), data) in part.iter().zip(verified) {
                        check()?;
                        install(path, data)?;
                    }
                    Ok(())
                },
            )
        })
    }

    // Preamble makes accidental interpretation as a legacy full upload
    // impossible. No retry on permission failure or uncertain delivery.
    pub(in crate::sync_server) fn upload_layouts(
        &self,
        files: &[(&str, Bytes)],
    ) -> Result<Option<Vec<bool>>> {
        let lineage = lineage(files.iter().map(|(path, _)| *path))?;
        let mut data = pack(files)?;
        data.splice(..0, *b"VL1\0");
        let reply = self
            .authorize(self.channel.client.put(format!("{}batch", self.prefix)))?
            .header("If-None-Match", "*")
            .header("X-Videron-Lineage", lineage)
            .header("X-Videron-Layout", "1")
            .content_type("application/octet-stream")
            .send(data.as_slice())
            .map_err(|err| self.channel.failure(err))?;
        if matches!(reply.status().as_u16(), 404 | 405 | 412 | 413 | 501) {
            return Ok(None);
        }
        let mut created = Vec::with_capacity(files.len());
        self.batch_response(reply, true, |status| {
            if status.len() != files.len() || status.iter().any(|&b| b > 1) {
                return Err(Error::Protocol);
            }
            created.extend(status.iter().map(|&b| b == 1));
            Ok(())
        })?;
        Ok(Some(created))
    }

    pub(in crate::sync_server) fn upload_group(
        &self,
        files: &[(&str, Bytes)],
        check: impl Fn() -> Result<()>,
    ) -> Result<Vec<bool>> {
        let mut created = Vec::with_capacity(files.len());
        transfer(files, &mut |part| {
            check()?;
            if let [(path, body)] = part {
                created.push(match self.upload(path, body) {
                    Ok(()) => true,
                    Err(Error::Changed) => false, // verify the winner against the next index
                    Err(e) => return Err(e),
                });
                return Ok(Step::Done);
            }
            let lineage = lineage(part.iter().map(|(path, _)| *path))?;
            let data = pack(part)?;
            let reply = self
                .authorize(self.channel.client.put(format!("{}batch", self.prefix)))?
                .header("If-None-Match", "*")
                .header("X-Videron-Lineage", lineage)
                .content_type("application/octet-stream")
                .send(data.as_slice())
                .map_err(|err| self.channel.failure(err))?;
            self.batch_response(reply, true, |status| {
                if status.len() != part.len() || status.iter().any(|&b| b > 1) {
                    return Err(Error::Protocol);
                }
                created.extend(status.iter().map(|&b| b == 1));
                Ok(())
            })
        })?;
        check()?;
        Ok(created)
    }
}

#[cfg(test)]
mod tests;
