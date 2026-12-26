//! Split only within one class of records. All object workers must finish
//! before any revision can become visible, on disk or on the server.
use super::*;
use crate::sync_server::remote::batch::{BYTES, RECORDS};
use zeroize::Zeroizing;

type Sent<'a> = (&'a str, [u8; 32], u64);

impl Project {
    pub(super) fn receive_records(
        &self,
        remote: &Remote,
        index: &Manifest,
        records: &[(&String, &String)],
        install: impl Fn(&str, &[u8]) -> Result<()> + Sync,
    ) -> Result<u64> {
        let boundary = records.partition_point(|(p, _)| p.contains("/objects/"));
        let mut bytes = 0;
        for chunk in [&records[..boundary], &records[boundary..]] {
            let counts = self.batches(remote, index, chunk, |r, group| {
                let mut count = 0u64;
                r.download_group(
                    group,
                    || self.cancel.check(),
                    |path, data| {
                        install(path, data)?;
                        count += data.len() as u64;
                        self.cancel.state.done.fetch_add(1, Ordering::Relaxed);
                        Ok(())
                    },
                )?;
                Ok(count)
            })?;
            bytes += counts.into_iter().sum::<u64>();
        }
        Ok(bytes)
    }

    pub(super) fn send_records<'a>(
        &self,
        remote: &Remote,
        index: &Manifest,
        files: &ServerFiles,
        records: &[&'a String],
        plaintext: bool,
        bases: &layout::Sources,
    ) -> Result<Vec<Sent<'a>>> {
        let groups = self.batches(remote, index, records, |r, group| {
            let mut sent = Vec::with_capacity(group.len());
            let mut send = |packet: &mut Vec<(&'a str, Zeroizing<Vec<u8>>)>| -> Result<()> {
                if plaintext && !bases.is_empty() {
                    let mut patches = Vec::new();
                    let mut indices = Vec::new();
                    for (i, (path, data)) in packet.iter().enumerate() {
                        self.cancel.check()?;
                        if 8 + path.len() + data.len() <= BYTES
                            && let Some(base) = bases.get(*path)
                            && let Some(patch) = layout::patch(files, index, base, data)
                        {
                            patches.push((*path, patch));
                            indices.push(i);
                        }
                    }
                    if !patches.is_empty()
                        && let Some(created) = r.upload_layouts(&patches)?
                    {
                        self.cancel
                            .state
                            .done
                            .fetch_add(created.len(), Ordering::Relaxed);
                        for ((i, (_, patch)), new) in
                            indices.into_iter().zip(patches).zip(created).rev()
                        {
                            let (path, data) = packet.swap_remove(i);
                            let bytes = if new { patch.len() as u64 } else { 0 };
                            sent.push((path, Sha256::digest(&data).into(), bytes));
                        }
                        if packet.is_empty() {
                            return Ok(());
                        }
                    }
                }
                let created = r.upload_group(packet, || self.cancel.check())?;
                self.cancel
                    .state
                    .done
                    .fetch_add(created.len(), Ordering::Relaxed);
                for ((path, data), new) in packet.drain(..).zip(created) {
                    let bytes = if new { data.len() as u64 } else { 0 };
                    sent.push((path, Sha256::digest(&data).into(), bytes));
                }
                Ok(())
            };
            let mut packet = Vec::with_capacity(group.len());
            let mut bytes = 0;
            for &path in group {
                self.cancel.check()?;
                let data = local(files.read(path))?;
                // Keep bulk imports batched. During normal editing the one
                // outgoing revision can reuse its parent's unchanged ranges.
                if plaintext
                    && records.len() == 1
                    && index.revision_delta
                    && path.contains("/revisions/")
                    && let Some(bytes) = self.send_revision(remote, index, files, path, &data)?
                {
                    self.cancel.state.done.fetch_add(1, Ordering::Relaxed);
                    return Ok(vec![(path.as_str(), Sha256::digest(&data).into(), bytes)]);
                }
                let size = 8 + path.len() + data.len();
                if !packet.is_empty() && bytes + size > BYTES {
                    send(&mut packet)?;
                    bytes = 0;
                }
                bytes += size;
                packet.push((path.as_str(), data));
                // A large attachment always travels alone through /file.
                // Release it before reading another record into memory.
                if bytes >= BYTES {
                    send(&mut packet)?;
                    bytes = 0;
                }
            }
            if !packet.is_empty() {
                send(&mut packet)?;
            }
            Ok(sent)
        })?;
        Ok(groups.into_iter().flatten().collect())
    }

    // Keep at most four requests in memory. Join every worker before making
    // revisions visible, publishing the working folder, or cleaning up staging.
    fn batches<I: Sync, T: Send>(
        &self,
        remote: &Remote,
        index: &Manifest,
        items: &[I],
        apply: impl Fn(&Remote, &[I]) -> Result<T> + Sync,
    ) -> Result<Vec<T>> {
        let limit = if index.batched { RECORDS } else { 1 };
        let n = items.len().div_ceil(limit);
        // Share the last few files across workers. For example, 130 files
        // travel in two groups of 65 instead of a long group and a tiny one.
        let width = items.len().div_ceil(n.max(1));
        let one = |r: &Remote, i: usize| {
            self.cancel.check()?;
            let first = i * width;
            apply(r, &items[first..items.len().min(first + width)])
        };
        if n <= 1 || items.len() < 24 {
            return (0..n).map(|i| one(remote, i)).collect();
        }
        let mut results = Vec::with_capacity(n);
        // ensure_child handles concurrent creation and reopens every parent
        // through its checked directory handle before publishing any file.
        let cursor = AtomicUsize::new(0);
        let work = |r: &Remote| {
            let mut out = Vec::new();
            loop {
                let i = cursor.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                match one(r, i) {
                    Ok(value) => out.push(value),
                    Err(e) => {
                        cursor.store(n, Ordering::Relaxed);
                        return Err(e);
                    }
                }
            }
            Ok(out)
        };
        std::thread::scope(|scope| {
            let mut tasks = Vec::new();
            for _ in 1..4.min(n) {
                let Ok(task) = std::thread::Builder::new().spawn_scoped(scope, || {
                    let worker = self.remote()?;
                    worker.use_window(index)?;
                    work(&worker)
                }) else {
                    break;
                };
                tasks.push(task);
            }
            results.extend(work(remote)?);
            for t in tasks {
                results.extend(t.join().map_err(|_| Error::Local)??)
            }
            Ok(results)
        })
    }
}
