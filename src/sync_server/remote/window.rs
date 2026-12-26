use super::*;
use crate::legacy_history::window::{Cut, Window};

impl Remote {
    pub(in crate::sync_server) fn use_window(&self, index: &Manifest) -> Result<(), Error> {
        if self.scope != index.scope {
            return Err(Error::Changed);
        }
        self.window
            .lock()
            .map_err(|_| Error::Local)?
            .clone_from(&index.window);
        Ok(())
    }

    pub(in crate::sync_server) fn read_window(
        &self,
        index: &Manifest,
        prior: Option<Window>,
    ) -> Result<Option<Window>, Error> {
        self.use_window(index)?;
        if index.window.is_empty() {
            if prior.is_some() {
                return Err(Error::Changed);
            }
            return Ok(None);
        }
        if prior.as_ref().is_some_and(|p| p.version == index.window) {
            return Ok(prior);
        }
        #[derive(Deserialize)]
        struct Reply {
            lineage: String,
            version: String,
            #[serde(default)]
            base: String,
            #[serde(deserialize_with = "crate::legacy_history::window::unique_edges")]
            retired: BTreeMap<String, Vec<String>>,
        }
        let (raw, _, _, _) = self.get(
            || {
                let req = self.channel.client.get(format!("{}window", self.prefix));
                if let Some(old) = prior.as_ref() {
                    req.query("since", old.version.as_str())
                } else {
                    req
                }
            },
            INDEX_BYTES,
        )?;
        let reply: Reply = serde_json::from_slice(&raw).map_err(|_| Error::Protocol)?;
        if reply.version != index.window || reply.lineage != index.lineage {
            return Err(Error::Changed);
        }
        let mut retired = reply.retired;
        if !reply.base.is_empty() {
            let mut old = prior
                .filter(|p| p.version == reply.base)
                .ok_or(Error::Changed)?;
            for (id, ps) in retired {
                if old.retired.insert(id, ps).is_some() {
                    return Err(Error::Protocol);
                }
            }
            retired = old.retired;
        } else if let Some(old) = prior
            && old
                .retired
                .iter()
                .any(|(id, ps)| retired.get(id) != Some(ps))
        {
            return Err(Error::Changed);
        }
        let w = Window {
            lineage: reply.lineage,
            version: reply.version,
            retired,
        };
        w.validate().map_err(|_| Error::Corrupt)?;
        Ok(Some(w))
    }

    // The server compares the exact index cursor inside its commit lock.
    // Update the in-memory receipt only after a complete response. Losing it
    // simply causes a normal cold index fetch on the next exchange.
    pub(in crate::sync_server) fn trim(
        &self,
        index: &mut Manifest,
        head: &str,
        cut: &Cut,
    ) -> Result<(), Error> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Plan<'a> {
            lineage: &'a str,
            main: &'a str,
            index_cursor: &'a str,
            head: &'a str,
            retire: &'a BTreeMap<String, Vec<String>>,
            objects: &'a [String],
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Receipt {
            version: String,
            cursor: String,
            index_cursor: String,
        }
        let raw = serde_json::to_vec(&Plan {
            lineage: &index.lineage,
            main: &index.main,
            index_cursor: &index.index_cursor,
            head,
            retire: &cut.retire,
            objects: &cut.objects,
        })
        .map_err(|_| Error::Local)?;
        if raw.len() > (16 << 20) {
            return Err(Error::History);
        }
        let response = self
            .authorize(self.channel.client.post(format!("{}window", self.prefix)))?
            .content_type("application/json")
            .send(raw.as_slice())
            .map_err(|e| self.channel.failure(e))?;
        let body = self.response(response, false, 4096)?;
        let receipt: Receipt = serde_json::from_slice(&body).map_err(|_| Error::Protocol)?;
        if !valid_id(&receipt.version)
            || receipt.version == index.window
            || [&receipt.cursor, &receipt.index_cursor]
                .iter()
                .any(|s| s.is_empty() || s.len() > 128 || s.chars().any(char::is_control))
        {
            return Err(Error::Protocol);
        }
        for (kind, id) in cut
            .retire
            .keys()
            .map(|id| ("revisions", id))
            .chain(cut.objects.iter().map(|id| ("objects", id)))
        {
            let path = format!(".videron-sync/{}/{kind}/{id}.json", index.lineage);
            index.files.remove(&path).ok_or(Error::Changed)?;
        }
        index.window = receipt.version;
        index.index_cursor = receipt.index_cursor;
        index.cursor = receipt.cursor;
        self.use_window(index)
    }
}
