//! Device grants are server-wide, independent of the selected project.
//! The list contains public IDs only. Neither those IDs nor host names are
//! credentials and a pairing code does not confer device management rights.
use super::{Access, Connection, Error, address::Prefs, login, restore, valid_id, wire};
use regex::Regex;
use serde::Deserialize;
use std::{collections::HashSet, path::Path, sync::LazyLock, time::Duration};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Unix milliseconds, or zero for a shared grant with no known activity.
    pub last_seen: i64,
    pub current: bool,
    pub legacy: bool,
}

fn parse(data: &[u8], current: &str) -> Result<Vec<Device>, Error> {
    // Match Go's unicode.IsPrint, including ASCII spaces but excluding
    // invisible direction markers, line separators and control characters.
    static PRINTABLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[\pL\pM\pN\pP\pS ]*\z").unwrap());
    let devices: Vec<Device> = serde_json::from_slice(data).map_err(|_| Error::Protocol)?;
    let mut ids = HashSet::with_capacity(devices.len());
    let mut found = false;
    let mut shared = false;
    for device in &devices {
        if !valid_id(&device.id)
            || !ids.insert(&device.id)
            || device.last_seen < 0
            || device.name.len() > 80
            || !PRINTABLE.is_match(&device.name)
        {
            return Err(Error::Protocol);
        }
        if device.legacy {
            if shared || device.current {
                return Err(Error::Protocol);
            }
            shared = true;
        } else if device.name.trim().is_empty() || device.last_seen == 0 {
            return Err(Error::Protocol);
        }
        if device.current {
            if found || device.id != current {
                return Err(Error::Protocol);
            }
            found = true;
        }
    }
    if !found {
        return Err(Error::Protocol);
    }
    Ok(devices)
}

impl Access {
    /// Empty for a shared credential.
    pub fn device_id(&self) -> &str {
        &self.device
    }

    /// Require a fresh password proof against the existing origin and pin.
    /// A shared token must never be passed as a previous device credential.
    pub fn verify_device(&self, dir: &Path, password: &str) -> Result<Connection, Error> {
        let saved = if self.device.is_empty() {
            restore(dir, self.origin())?.filter(|a| a.pin == self.pin && !a.device.is_empty())
        } else {
            None
        };
        let previous = saved.as_ref().unwrap_or(self);
        let conn = login(dir, self.origin(), password, false, Some(previous))?;
        if conn.access.device.is_empty() {
            return Err(Error::DeviceUnsupported);
        }
        Ok(conn)
    }

    pub fn list_devices(&self, dir: &Path) -> Result<Vec<Device>, Error> {
        let mut response = self.device_request(dir, None)?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(64 << 10)
            .read_to_vec()
            .map_err(|_| Error::Protocol)?;
        parse(&bytes, self.device_id())
    }

    pub fn revoke_device(&self, dir: &Path, id: &str) -> Result<(), Error> {
        if !valid_id(id) {
            return Err(Error::Code);
        }
        if id == self.device_id() {
            return Err(Error::DeviceCurrent);
        }
        self.device_request(dir, Some(id))?;
        Ok(())
    }

    fn device_request(
        &self,
        dir: &Path,
        target: Option<&str>,
    ) -> Result<ureq::http::Response<ureq::Body>, Error> {
        let (_, strict) = Prefs::configured(dir, self.origin()).map_err(|_| Error::Settings)?;
        let channel = wire::Channel::new(
            &self.endpoint,
            Some(self.pin.clone()),
            strict,
            Duration::from_secs(30),
        );
        let url = format!("{}/v1/devices", self.origin());
        let request = match target {
            None => channel.client.get(url),
            Some(id) => channel.client.delete(format!("{url}/{id}")),
        };
        let response = wire::authorize(request, &self.token)?
            .call()
            .map_err(|e| channel.failure(e))?;
        match response.status().as_u16() {
            200 if target.is_none() => Ok(response),
            204 if target.is_some() => Ok(response),
            401 => Err(Error::Auth),
            403 => Err(Error::DeviceRelogin),
            404 | 405 => Err(Error::DeviceUnsupported),
            409 => Err(Error::DeviceCurrent),
            429 => Err(Error::Rate),
            500..=599 => Err(Error::Offline),
            _ => Err(Error::Protocol),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn list_requires_unique_ids_one_current_owner_and_at_most_one_shared_grant() {
        let id = "a".repeat(64);
        let current =
            json!({"id":id,"name":"Ноутбук 1","lastSeen":1234,"current":true,"legacy":false});
        let other = json!({"id":"b".repeat(64),"name":"Ноутбук 1","lastSeen":4321,"current":false,"legacy":false});
        let shared =
            json!({"id":"c".repeat(64),"name":"","lastSeen":0,"current":false,"legacy":true});
        let decode = |rows: serde_json::Value| parse(rows.to_string().as_bytes(), &id);
        let devices = decode(json!([other, current, shared])).unwrap();
        assert_eq!(devices.len(), 3);
        assert!(devices[1].current && devices[2].legacy);
        for rows in [
            json!([]),
            json!([other]),
            json!([current, other, other]),
            json!([current,shared,{"id":"d".repeat(64),"name":"","lastSeen":0,"current":false,"legacy":true}]),
        ] {
            assert_eq!(decode(rows), Err(Error::Protocol));
        }
        for (field, invalid) in [
            ("id", json!("../bad")),
            ("id", json!("A".repeat(64))),
            ("id", json!("b".repeat(64))),
            ("legacy", json!(true)),
            ("lastSeen", json!(0)),
            ("lastSeen", json!(-1)),
            ("name", json!(" \t")),
            ("name", json!("  ")),
            ("name", json!("a\u{202e}b")),
            ("name", json!("Я".repeat(41))),
        ] {
            let mut row = current.clone();
            row[field] = invalid;
            assert_eq!(decode(json!([row])), Err(Error::Protocol));
        }
        let mut second_current = other;
        second_current["current"] = json!(true);
        assert_eq!(
            decode(json!([current, second_current])),
            Err(Error::Protocol)
        );
        assert_eq!(parse(b"[]", ""), Err(Error::Protocol));
    }
}
