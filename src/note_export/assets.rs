use super::{ASSETS, Context, INVALID, LIMIT, Result, markdown::label, named, relative};
use base64::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(crate) fn raster(src: &str) -> Option<(&'static str, Vec<u8>)> {
    let (meta, payload) = src.split_once(',')?;
    if meta.len() > 32 || payload.len() > (64usize << 20).div_ceil(3) * 4 {
        return None;
    }
    let meta = meta.to_ascii_lowercase();
    let mime = meta.strip_prefix("data:image/")?.strip_suffix(";base64")?;
    let data = BASE64_STANDARD.decode(payload).ok()?;
    let kind = crate::note_import::raster_type(&data)?;
    if kind != mime && !(kind == "jpeg" && mime == "jpg") {
        return None;
    }
    Some((if kind == "jpeg" { "jpg" } else { kind }, data))
}

impl Context<'_> {
    fn asset(&mut self, stem: &str, ext: &str, data: Vec<u8>) -> Result<String> {
        if self.batch.summary.images + self.batch.summary.attachments == 0 {
            self.batch.directories.push(ASSETS.into());
        }
        let path = self.names.path(ASSETS, stem, ext)?;
        self.add(path.clone(), data)?;
        Ok(path)
    }

    pub(super) fn image(&mut self, block: &Value) -> Result<String> {
        self.check()?;
        let alt = named(block["alt"].as_str().unwrap_or_default(), "Изображение");
        let caption = label(alt);
        let Some((kind, bytes)) = block["src"].as_str().and_then(raster) else {
            self.batch.summary.skipped_images += 1;
            return Ok(caption);
        };
        let hash = Sha256::digest(&bytes).into();
        if !self.images.contains_key(&hash) {
            let name = block["fileName"].as_str().unwrap_or(alt);
            let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
            let stem = base
                .rsplit_once('.')
                .filter(|(_, ext)| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "jpeg" | "jpg" | "png" | "gif" | "webp" | "bmp" | "avif"
                    )
                })
                .map_or(base, |(name, _)| name);
            let path = self.asset(named(stem, "Image"), &format!(".{kind}"), bytes)?;
            self.images.insert(hash, path);
            self.batch.summary.images += 1;
        }
        Ok(format!(
            "![{caption}]({})",
            relative(self.source, &self.images[&hash])
        ))
    }

    pub(super) fn attachment(&mut self, block: &Value) -> Result<String> {
        self.check()?;
        let name = named(
            block["name"]
                .as_str()
                .unwrap_or_default()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default(),
            "Вложение",
        );
        let payload = block["data"].as_str().ok_or(INVALID)?;
        if payload.len() > (64usize << 20).div_ceil(3) * 4 {
            return Err(LIMIT);
        }
        let data = BASE64_STANDARD
            .decode(payload)
            .map_err(|_| "Не удалось прочитать вложение. Экспорт отменён")?;
        let path = self.asset(name, ".bin", data)?;
        self.batch.summary.attachments += 1;
        Ok(format!(
            "[{}]({})",
            label(name),
            relative(self.source, &path)
        ))
    }
}
