//! Project backup API v1. Keep archives on the streaming path, including
//! encrypted snapshots kept since before workspace protection was enabled.
use super::*;
use crate::sync_server::project::{Backup, Backups};
use std::io::Read;
use ureq::http::{HeaderMap, Response};

const MAX_TRANSFER: u64 = 70 << 30;

fn download_format(h: &HeaderMap, item: &Backup) -> Result<&'static str, Error> {
    if one(h, "X-Videron-Backup-ID") != Some(item.id.as_str()) {
        return Err(Error::Protocol);
    }
    let size = if h.contains_key("Content-Length") {
        let raw = one(h, "Content-Length").ok_or(Error::Protocol)?;
        Some(
            raw.parse::<u64>()
                .ok()
                .filter(|n| (1..=MAX_TRANSFER).contains(n) && n.to_string() == raw)
                .ok_or(Error::Protocol)?,
        )
    } else {
        None
    };
    match one(h, "X-Videron-Backup-Format") {
        // Tar has extra headers and padding. It normally arrives chunked.
        Some("tar") if size.is_none_or(|n| n >= item.size) => Ok("tar"),
        Some("vdb") if item.encrypted && size.is_none_or(|n| n == item.size) => Ok("vdb"),
        _ => Err(Error::Protocol),
    }
}

impl Remote {
    pub(crate) fn backup_manifest(&self, cancel: &EventCancel) -> Result<Manifest, Error> {
        cancel.run(&self.channel.client, || self.manifest(None))
    }

    fn backup_response(
        &self,
        result: Result<Response<ureq::Body>, ureq::Error>,
    ) -> Result<Response<ureq::Body>, Error> {
        let res = result.map_err(|e| self.channel.failure(e))?;
        let api = one(res.headers(), "X-Videron-Backups-API") == Some("1");
        match res.status().as_u16() {
            200 if !wire::project_matches(res.headers(), &self.project) => Err(Error::Protocol),
            200 if api => Ok(res),
            401 | 403 => Err(Error::Auth),
            404 if api => Err(Error::BackupChanged),
            200 | 404 | 405 | 501 => Err(Error::BackupUnsupported),
            409 => Err(Error::BackupBusy),
            410 => Err(wire::gone(res.headers(), &self.project)),
            412 => Err(Error::BackupChanged),
            429 => Err(Error::Rate),
            507 => Err(Error::Backup),
            500..=599 => Err(Error::Offline),
            _ => Err(Error::Protocol),
        }
    }

    /// Limit zero in POST selects a one-time capture, a positive limit in
    /// PATCH sets retention. Never retry a mutation after a lost response.
    pub(crate) fn backup_catalog(
        &self,
        lineage: &str,
        encrypted: bool,
        change: Option<(&str, u8)>,
        cancel: &EventCancel,
    ) -> Result<Backups, Error> {
        cancel.run(&self.channel.client, || {
            let url = format!("{}backups", self.prefix);
            let result = if let Some((revision, limit)) = change {
                let req = if limit == 0 {
                    self.channel.client.post(url)
                } else {
                    self.channel.client.patch(url)
                };
                let raw = serde_json::json!({"revision":revision,"limit":limit}).to_string();
                self.authorize(req)?
                    .header("X-Videron-Lineage", lineage)
                    .content_type("application/json")
                    .send(raw.as_str())
            } else {
                self.authorize(self.channel.client.get(url))?
                    .header("X-Videron-Lineage", lineage)
                    .call()
            };
            let bytes = self.response(self.backup_response(result)?, false, 4 << 20)?;
            Backups::parse(&bytes, encrypted)
        })
    }

    pub(crate) fn download_backup<T>(
        &self,
        lineage: &str,
        item: &Backup,
        cancel: &EventCancel,
        consume: impl FnOnce(&str, &mut dyn Read) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if !valid_id(&item.id) {
            return Err(Error::BackupChanged);
        }
        cancel.run(&self.channel.client, || {
            let result = self
                .authorize(self.channel.client.get(format!("{}backups", self.prefix)))?
                .header("X-Videron-Lineage", lineage)
                .query("id", item.id.as_str())
                .config()
                .timeout_global(Some(Duration::from_secs(900)))
                .build()
                .call();
            let mut reply = self.backup_response(result)?;
            let format = download_format(reply.headers(), item)?;
            // A proxy can remove Content-Length. Bound the observed body
            // independently, with one extra byte to detect overruns.
            let bound = if format == "vdb" {
                item.size
            } else {
                MAX_TRANSFER
            };
            let mut reader = reply.body_mut().as_reader().take(bound + 1);
            let restored = consume(format, &mut reader)?;
            if reader.limit() == 0 || bound + 1 - reader.limit() < item.size {
                return Err(Error::Protocol);
            }
            Ok(restored)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_selector_and_size_are_checked_before_reading_any_archive() {
        let mut item = Backup {
            id: "a".repeat(64),
            kind: "manual".into(),
            created: 1,
            size: 12345,
            encrypted: true,
        };
        let mut h = HeaderMap::new();
        h.insert("X-Videron-Backup-ID", item.id.parse().unwrap());
        h.insert("X-Videron-Backup-Format", "tar".parse().unwrap());
        assert_eq!(download_format(&h, &item), Ok("tar"));
        h.insert("Content-Length", "14000".parse().unwrap());
        assert_eq!(download_format(&h, &item), Ok("tar"));
        h.insert("X-Videron-Backup-Format", "vdb".parse().unwrap());
        assert_eq!(download_format(&h, &item), Err(Error::Protocol));
        h.insert("Content-Length", "12345".parse().unwrap());
        assert_eq!(download_format(&h, &item), Ok("vdb"));
        h.remove("Content-Length");
        assert_eq!(download_format(&h, &item), Ok("vdb")); // streamed by a proxy
        item.encrypted = false;
        assert_eq!(download_format(&h, &item), Err(Error::Protocol));
        h.insert("X-Videron-Backup-Format", "tar".parse().unwrap());
        h.append("X-Videron-Backup-ID", item.id.parse().unwrap());
        assert_eq!(download_format(&h, &item), Err(Error::Protocol));
        h.insert("X-Videron-Backup-ID", "b".repeat(64).parse().unwrap());
        assert_eq!(download_format(&h, &item), Err(Error::Protocol));
    }
}
