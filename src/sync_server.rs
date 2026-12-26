//! Videron Sync v1. A verified catalog is not a synchronized workspace.
//! This layer never reads a workspace or acknowledges note delivery.
pub mod address;
mod auth;
mod catalog;
mod devices;
pub use devices::Device;
pub mod project;
pub use project::{Audit, AuditFile};
pub mod remote;
mod wire;
use crate::{device::index, legacy_history::valid_id};
use address::{Endpoint, Prefs};
use base64::prelude::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use wire::Request;
use zeroize::Zeroizing;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Address,
    Password,
    Auth,
    Rate,
    Offline,
    Protocol,
    Certificate,
    Policy,
    Legacy,
    Changed,
    Missing,
    Deleted,
    Name,
    Exists,
    NotEmpty,
    WrongFolder,
    Space,
    Corrupt,
    Local,
    History,
    Cancelled,
    Settings,
    Device,
    DeviceCurrent,
    DeviceUnsupported,
    DeviceRelogin,
    Protected,
    BackupPolicy,
    BackupChanged,
    BackupBusy,
    BackupUnsupported,
    BackupInvalid,
    ProtectionUnsupported,
    ProtectionWindow,
    ProtectionPending,
    ProtectionPassword,
    Backup,
    Code,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Changed => "Данные изменились во время сверки. Повторите попытку",
            Self::Missing => "Проект недоступен. Обновите список проектов",
            Self::Deleted => "Проект удалён на сервере. Локальные файлы сохранены",
            Self::Name => "Введите название от 1 до 80 символов в одну строку",
            Self::Exists => "Проект с таким названием уже есть на сервере",
            Self::NotEmpty => "Выберите пустую папку или рабочую копию этого проекта",
            Self::WrongFolder => "Эта папка не подходит для проекта. Выберите другую",
            Self::Space => "У рабочей копии другое происхождение или изменилась защита проекта",
            Self::Corrupt => "Не удалось проверить содержимое проекта. Повторите загрузку",
            Self::History => {
                "Не удалось сократить историю. Проверьте копию и завершите слияние версий."
            }
            Self::Local => "Проверьте рабочую папку и доступ к ней на этом компьютере",
            Self::Cancelled => "Обмен остановлен",
            Self::Address => "Введите домен или адрес HTTPS без пути и параметров",
            Self::Password => "Введите пароль сервера (до 1 024 байт, одна строка)",
            Self::Auth => "Нет доступа. Проверьте пароль или войдите заново",
            Self::Rate => "Слишком много попыток. Повторите через минуту",
            Self::Offline => "Сервер недоступен. Проверьте адрес и подключение к сети",
            Self::Legacy => "Для управления проектами обновите Videron Sync на сервере",
            Self::Protocol => {
                "Не удалось получить ответ Videron Sync. Проверьте адрес и версию сервера"
            }
            Self::Certificate => "Сертификат не соответствует серверу. Проверьте адрес у владельца",
            Self::Policy => "Сервер не подтвердил постквантовый обмен. Соединение остановлено",
            Self::Settings => "Проверьте настройки сервера на этом устройстве",
            Self::Device => "Проверьте доступ к системному хранилищу учётных данных",
            Self::DeviceCurrent => "Чтобы отключить этот компьютер, отключитесь от сервера",
            Self::DeviceUnsupported => {
                "Для управления устройствами обновите Videron Sync на сервере"
            }
            Self::DeviceRelogin => "Для управления устройствами войдите с паролем сервера",
            Self::Protected => {
                "Проект зашифрован на другом устройстве. Введите пароль пространства, чтобы продолжить синхронизацию"
            }
            Self::BackupChanged => "Список копий изменился. Обновите список и повторите выбор",
            Self::BackupBusy => {
                "Проект занят. Дождитесь окончания синхронизации и повторите попытку"
            }
            Self::BackupUnsupported => "Для управления копиями обновите Videron Sync на сервере",
            Self::BackupInvalid => {
                "Не удалось проверить резервную копию. Исходное пространство не изменено"
            }
            Self::BackupPolicy => "Изменились условия хранения копий. Проверьте их ещё раз",
            Self::ProtectionWindow => {
                "После сокращения истории шифрование на месте недоступно. Создайте защищённую копию в отдельном проекте."
            }
            Self::ProtectionUnsupported => {
                "Обновите Videron Sync для шифрования существующего проекта"
            }
            Self::ProtectionPending => {
                "Проверьте подключение и повторите шифрование с тем же паролем. Сервер мог уже принять изменения"
            }
            Self::ProtectionPassword => "Неверный пароль пространства или повреждённая запись",
            Self::Backup => {
                "Сервер не смог обработать резервные копии. Проверьте доступность хранилища и свободное место"
            }
            Self::Code => "Проверьте код подключения Videron Sync",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Tls {
    pub pin: String,
    pub version: &'static str,
    pub exchange: String,
    pub hybrid: bool,
}
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub name: String,
    // The default project has a label in the UI even if its wire name is "".
    #[serde(skip)]
    unnamed: bool,
}
#[derive(Clone)]
pub struct Access {
    endpoint: Endpoint,
    pin: String,
    token: Zeroizing<String>,
    device: String,
    paired: bool,
}
pub struct Connection {
    pub access: Access,
    pub tls: Tls,
    pub projects: Vec<Project>,
    pub strict: bool,
    pub catalog: bool,
    pub can_manage: bool,
}

fn slot(dir: &Path, origin: &str) -> (PathBuf, String) {
    let directory = dir.join("server-access");
    let mut hash = Sha256::new();
    hash.update(b"Videron Sync access v1\0");
    hash.update(directory.as_os_str().as_encoded_bytes());
    hash.update([0]);
    hash.update(origin);
    (
        directory,
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    )
}
pub fn remembered(dir: &Path, origin: &str) -> Result<bool, Error> {
    let (path, id) = slot(dir, origin);
    index::enabled(&path, &id).map_err(|_| Error::Device)
}
pub fn forget(dir: &Path, origin: &str) -> Result<(), Error> {
    let (path, id) = slot(dir, origin);
    index::delete(&path, &id).map_err(|_| Error::Device)
}
pub fn restore(dir: &Path, origin: &str) -> Result<Option<Access>, Error> {
    let (path, id) = slot(dir, origin);
    let Some(bytes) = index::get(&path, &id).map_err(|_| Error::Device)? else {
        return Ok(None);
    };
    decode_access(origin, &id, &bytes).map(Some)
}
fn decode_access(origin: &str, id: &str, bytes: &[u8]) -> Result<Access, Error> {
    let bytes = std::str::from_utf8(bytes).map_err(|_| Error::Device)?;
    if !bytes.is_ascii()
        || !matches!(bytes.len(), 193 | 257)
        || !bytes.starts_with(id)
        || !matches!(bytes.as_bytes()[64], b'0' | b'1')
        || !valid_id(&bytes[65..129])
        || !valid_id(&bytes[129..193])
        || bytes.len() == 257 && !valid_id(&bytes[193..])
    {
        return Err(Error::Device);
    }
    let endpoint = address::endpoints(origin)
        .map_err(|_| Error::Device)?
        .into_iter()
        .find(|e| e.address == origin && e.tunnel == (bytes.as_bytes()[64] == b'1'))
        .ok_or(Error::Device)?;
    Ok(Access {
        endpoint,
        pin: bytes[65..129].into(),
        token: Zeroizing::new(bytes[129..193].into()),
        device: bytes[193..].into(),
        // A pre-device saved credential may be a pairing code. Require
        // password login before the first catalog change in that case.
        paired: bytes.len() == 193,
    })
}

impl Access {
    pub fn origin(&self) -> &str {
        &self.endpoint.address
    }
    pub fn tunnel(&self) -> bool {
        self.endpoint.tunnel
    }
    pub fn remember(&self, dir: &Path) -> Result<(), Error> {
        let (path, id) = slot(dir, self.origin());
        let data = Zeroizing::new(format!(
            "{id}{}{}{}{}",
            u8::from(self.tunnel()),
            self.pin,
            self.token.as_str(),
            self.device
        ));
        index::put(&path, &id, data.as_bytes()).map_err(|_| Error::Device)
    }

    /// A delayed 401 may belong to a grant that has since been replaced in
    /// another window. Compare and remove under the same device-store lock.
    pub fn forget_if_current(&self, dir: &Path) -> Result<(), Error> {
        let (path, id) = slot(dir, self.origin());
        index::delete_if(&path, &id, |value| {
            decode_access(self.origin(), &id, value)
                .is_ok_and(|saved| saved.pin == self.pin && saved.token == self.token)
        })
        .map_err(|_| Error::Device)
    }

    fn catalog(self, strict: bool) -> Result<Connection, Error> {
        let (response, catalog) = match wire::call(
            &self.endpoint,
            strict,
            Request::Projects(&self.pin, &self.token),
        ) {
            Ok(data) => (data, true),
            Err(Error::Legacy) => (
                wire::call(
                    &self.endpoint,
                    strict,
                    Request::Summary(&self.pin, &self.token),
                )?,
                false,
            ),
            Err(e) => return Err(e),
        };
        let can_manage = catalog && response.can_manage;
        let projects = if catalog {
            catalog::parse(&response.data, can_manage)?
        } else {
            let m: serde_json::Value =
                serde_json::from_slice(&response.data).map_err(|_| Error::Protocol)?;
            if !m["cursor"].is_string() || !m["lineage"].is_string() {
                return Err(Error::Protocol);
            }
            vec![Project::unnamed_default()]
        };
        Ok(Connection {
            access: self,
            tls: response.tls,
            projects,
            strict,
            catalog,
            can_manage,
        })
    }
    pub fn check(&self, dir: &Path) -> Result<Connection, Error> {
        let (_, strict) = Prefs::configured(dir, self.origin()).map_err(|_| Error::Settings)?;
        match self.clone().catalog(strict) {
            Err(e @ (Error::Offline | Error::Certificate | Error::Policy)) => {
                let mut other = self.clone();
                other.endpoint.tunnel = !other.endpoint.tunnel;
                other
                    .catalog(strict)
                    .map_err(|fallback| prefer(e, fallback))
            }
            result => result,
        }
    }
}

fn prefer(a: Error, b: Error) -> Error {
    let rank = |e| match e {
        Error::Offline => 0,
        Error::Protocol => 1,
        Error::Certificate => 2,
        Error::Policy => 3,
        _ => 4,
    };
    if rank(b) > rank(a) { b } else { a }
}

#[derive(Deserialize)]
struct Challenge {
    session: String,
    message: String,
}
#[derive(Deserialize)]
struct Grant {
    token: String,
    #[serde(default, rename = "deviceId")]
    device: String,
}

fn enroll(
    endpoint: Endpoint,
    password: &str,
    strict: bool,
    previous: Option<&Access>,
) -> Result<Access, Error> {
    let (client, first) = auth::begin(password).map_err(|_| Error::Password)?;
    let start = format!(r#"{{"message":"{}"}}"#, BASE64_STANDARD.encode(first));
    let reply = wire::call(&endpoint, strict, Request::Begin(start.as_bytes()))?;
    let pin = reply.tls.pin;
    if previous.is_some_and(|p| p.origin() == endpoint.address && p.pin != pin) {
        return Err(Error::Certificate);
    }
    let challenge: Challenge = serde_json::from_slice(&reply.data).map_err(|_| Error::Protocol)?;
    if !valid_id(&challenge.session) {
        return Err(Error::Protocol);
    }
    let response = BASE64_STANDARD
        .decode(challenge.message)
        .map_err(|_| Error::Protocol)?;
    if response.len() != 320 {
        return Err(Error::Protocol);
    }
    let proof = Zeroizing::new(client.finish(&response, &pin).map_err(|_| Error::Auth)?);
    let prior = previous
        .filter(|p| p.origin() == endpoint.address && p.pin == pin && !p.device.is_empty())
        .map(|p| p.token.as_str())
        .unwrap_or_default();
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Videron".into());
    let name = serde_json::to_string(&name.chars().take(64).collect::<String>())
        .map_err(|_| Error::Protocol)?;
    let finish = Zeroizing::new(format!(
        r#"{{"session":"{}","message":"{}","deviceName":{name},"previousToken":"{prior}"}}"#,
        challenge.session,
        BASE64_STANDARD.encode(proof.as_slice())
    ));
    let reply = wire::call(&endpoint, strict, Request::Finish(&pin, finish.as_bytes()))?;
    let grant: Grant = serde_json::from_slice(&reply.data).map_err(|_| Error::Protocol)?;
    let token = Zeroizing::new(grant.token);
    if !valid_id(&token)
        || (!grant.device.is_empty()
            && (!valid_id(&grant.device) || grant.device == token.as_str()))
    {
        return Err(Error::Protocol);
    }
    Ok(Access {
        endpoint,
        pin,
        token,
        device: grant.device,
        paired: false,
    })
}

pub fn login(
    dir: &Path,
    input: &str,
    password: &str,
    strict: bool,
    previous: Option<&Access>,
) -> Result<Connection, Error> {
    address::endpoints(input).map_err(|_| Error::Address)?;
    let (routes, required) = Prefs::configured(dir, input).map_err(|_| Error::Settings)?;
    let mut best = Error::Offline;
    let mut saved = None;
    for ep in routes {
        let prior = previous.filter(|access| access.origin() == ep.address);
        if prior.is_none()
            && saved
                .as_ref()
                .is_none_or(|a: &Access| a.origin() != ep.address)
        {
            saved = restore(dir, &ep.address)?;
        }
        match enroll(ep, password, strict || required, prior.or(saved.as_ref())) {
            Ok(access) => return access.catalog(strict || required),
            Err(e @ (Error::Auth | Error::Rate | Error::Password)) => return Err(e),
            Err(e) => best = prefer(best, e),
        }
    }
    Err(best)
}

pub fn pair(dir: &Path, code: &str, strict: bool) -> Result<Connection, Error> {
    let (raw, keys) = code
        .trim()
        .strip_prefix("videron-sync://")
        .and_then(|v| v.split_once('#'))
        .ok_or(Error::Code)?;
    let (pin, token) = keys
        .split_once('.')
        .filter(|(p, t)| valid_id(p) && valid_id(t))
        .ok_or(Error::Code)?;
    let ep = address::endpoints(raw).map_err(|_| Error::Code)?.remove(0);
    if raw.trim_end_matches('/') != &ep.address[8..] {
        return Err(Error::Code);
    }
    let (_, required) = Prefs::configured(dir, &ep.address).map_err(|_| Error::Settings)?;
    if restore(dir, &ep.address)?.is_some_and(|prior| prior.pin != pin) {
        return Err(Error::Certificate);
    }
    let access = Access {
        endpoint: ep,
        pin: pin.into(),
        token: Zeroizing::new(token.into()),
        device: String::new(),
        paired: true,
    };
    if strict && !required {
        match access.clone().catalog(true) {
            Err(Error::Offline | Error::Certificate) => {
                let mut alt = access;
                alt.endpoint.tunnel = !alt.endpoint.tunnel;
                alt.catalog(true)
            }
            r => r,
        }
    } else {
        access.check(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, thread, time::Duration};
    fn state(mode: &str) {
        let control = env::var("VIDERON_SERVER_CONTROL").unwrap();
        fs::write(&control, mode).unwrap();
        for _ in 0..250 {
            if fs::read_to_string(format!("{control}.state"))
                .as_deref()
                .ok()
                == Some(mode)
            {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("test server did not switch")
    }
    #[test]
    fn rejects_bad_pair_code_without_network() {
        let dir = tempfile::tempdir().unwrap();
        for code in [
            "",
            "https://127.0.0.1:2345",
            "videron-sync://invalid/#token",
        ] {
            assert!(matches!(pair(dir.path(), code, false), Err(Error::Code)));
        }
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }
    #[test]
    #[ignore = "requires tools/server-test.ps1 -Tunnel"]
    fn go_server() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let url = env::var("VIDERON_SERVER_URL").unwrap();
        let tunnel = env::var("VIDERON_SERVER_TUNNEL_URL").unwrap();
        let password = Zeroizing::new(env::var("VIDERON_SERVER_PASSWORD").unwrap());
        let pin = env::var("VIDERON_SERVER_PIN").unwrap();
        let classic = env::var("VIDERON_SERVER_CLASSIC").unwrap() == "1";
        for origin in [&url, &tunnel] {
            assert!(origin.starts_with("https://127.0.0.1:"))
        }
        assert!(matches!(
            login(dir, &url, "not the fixture password", false, None),
            Err(Error::Auth)
        ));
        let start = std::time::Instant::now();
        let direct = login(dir, &url, &password, false, None).expect("direct");
        let direct_login = start.elapsed();
        assert_eq!(direct.tls.pin, pin);
        assert_eq!(direct.tls.hybrid, !classic);
        assert!(!direct.access.tunnel());
        assert_eq!(direct.projects.len(), 2);
        assert!(direct.projects.iter().any(|p| p.name == "Studio"));
        let start = std::time::Instant::now();
        let relay = login(dir, &tunnel, &password, false, None).expect("tunnel");
        let relay_login = start.elapsed();
        assert_eq!(relay.tls.pin, pin);
        assert_eq!(relay.tls.hybrid, !classic);
        assert!(relay.access.tunnel());
        assert_eq!(relay.projects.len(), 2);
        let pair_code = Zeroizing::new(env::var("VIDERON_SERVER_PAIR").unwrap());
        let paired = pair(dir, &pair_code, false).expect("pair");
        assert_eq!(paired.tls.pin, pin);
        assert!(!paired.access.can_edit_catalog());
        assert_eq!(
            paired.access.create_project(dir, "Disabled"),
            Err(Error::Auth)
        );
        let mut changed = direct.access.clone();
        changed.pin = "0".repeat(64);
        assert!(matches!(changed.check(dir), Err(Error::Certificate)));
        assert_eq!(
            project::Project::new(dir, &changed, "", Default::default()).audit(),
            Err(Error::Certificate)
        );
        assert_eq!(changed.list_devices(dir), Err(Error::Certificate));
        assert_eq!(
            changed.revoke_device(dir, relay.access.device_id()),
            Err(Error::Certificate)
        );
        assert_eq!(paired.access.list_devices(dir), Err(Error::DeviceRelogin));
        assert_eq!(
            paired.access.revoke_device(dir, relay.access.device_id()),
            Err(Error::DeviceRelogin)
        );
        let grants = relay.access.list_devices(dir).unwrap();
        assert_ne!(direct.access.device_id(), relay.access.device_id());
        assert!(
            grants
                .iter()
                .any(|d| d.current && d.id == relay.access.device_id())
        );
        assert!(
            grants
                .iter()
                .any(|d| !d.current && d.id == direct.access.device_id())
        );
        assert!(grants.iter().any(|d| d.legacy));
        let strict = Prefs {
            address: url.clone(),
            strict: true,
        };
        strict.save(dir).unwrap();
        let result = direct.access.check(dir);
        if classic {
            assert!(matches!(result, Err(Error::Policy)));
            assert_eq!(direct.access.list_devices(dir), Err(Error::Policy));
            assert_eq!(
                direct.access.revoke_device(dir, relay.access.device_id()),
                Err(Error::Policy)
            );
            assert!(matches!(
                login(dir, &url, &password, false, None),
                Err(Error::Policy)
            ));
        } else {
            assert!(result.unwrap().tls.hybrid)
        }
        Prefs {
            address: url.clone(),
            strict: false,
        }
        .save(dir)
        .unwrap();
        state("off");
        assert!(matches!(direct.access.check(dir), Err(Error::Offline)));
        state("on");
        for (route, access, elapsed) in [
            ("direct", &direct.access, direct_login),
            ("tunnel", &relay.access, relay_login),
        ] {
            let start = std::time::Instant::now();
            for _ in 0..5 {
                assert_eq!(access.check(dir).unwrap().projects.len(), 2);
            }
            println!(
                "{route} login {elapsed:?}, catalog {:?} mean",
                start.elapsed() / 5
            );
        }
        let again = login(dir, &url, &password, false, Some(&direct.access)).unwrap();
        assert_eq!(again.access.device, direct.access.device);
        assert!(relay.catalog && relay.can_manage && relay.access.can_edit_catalog());
        let initial = relay.access.create_project(dir, "Общий проект").unwrap();
        let view = again.access.check(dir).unwrap();
        assert!(view.projects.contains(&initial));
        let renamed = relay
            .access
            .rename_project(dir, &initial, "Новый проект")
            .unwrap();
        assert_eq!(renamed.id, initial.id);
        assert_eq!(
            again.access.delete_project(dir, &initial),
            Err(Error::Changed)
        );
        assert!(again.access.check(dir).unwrap().projects.contains(&renamed));
        relay.access.delete_project(dir, &renamed).unwrap();
        assert_eq!(again.access.check(dir).unwrap().projects.len(), 2);
        let old = remote::Remote::new(dir, &again.access, &initial.id).unwrap();
        assert!(matches!(old.manifest(None), Err(Error::Deleted)));
        // Publish via the WebSocket relay and receive via direct TLS. The
        // working folders and device credentials are independent.
        let source = tempfile::tempdir().unwrap();
        let other_profile = tempfile::tempdir().unwrap();
        let space = crate::storage::Store::create_workspace(
            &source.path().join("Videron.space"),
            "Relay",
            None,
        )
        .unwrap();
        let file = space
            .store
            .create_note("Tunnel fixture", "sample", None, 0., 0.)
            .unwrap();
        let name = relay.projects.iter().find(|p| p.name == "Studio").unwrap();
        let send = project::Project::new(dir, &relay.access, &name.id, Default::default());
        let recv = project::Project::new(
            other_profile.path(),
            &again.access,
            &name.id,
            Default::default(),
        );
        send.publish(
            &file.store,
            &crate::save_layout::Layout::capture(&file.file.maps),
        )
        .unwrap();
        let inventory = send.audit().unwrap();
        assert!(inventory.count() > 1);
        assert_eq!(recv.audit().unwrap(), inventory);
        let dest = recv.open().unwrap().unwrap();
        let opened = crate::storage::Store::open(dest.path(), None).unwrap();
        assert_eq!(opened.store.current_space().notes, 1);
        assert_eq!(opened.file.maps[0].scene.nodes[0].title, "Tunnel fixture");
        assert!(!remembered(dir, &url).unwrap());
        #[cfg(windows)]
        {
            again.access.remember(dir).unwrap();
            let saved = restore(dir, &url);
            let other = restore(dir, &tunnel);
            paired.access.forget_if_current(dir).unwrap();
            assert!(remembered(dir, &url).unwrap());
            let upgraded = paired.access.verify_device(dir, &password).unwrap();
            assert_eq!(upgraded.access.device_id(), direct.access.device_id());
            upgraded.access.forget_if_current(dir).unwrap();
            assert!(other.unwrap().is_none());
            assert!(restore(dir, &url).unwrap().is_none());
            assert_eq!(
                saved.unwrap().unwrap().check(dir).unwrap().projects.len(),
                2
            );
        }
        // A DELETE through the WebSocket relay invalidates the same grant
        // over direct TLS for both copies and every project on this origin.
        assert_eq!(relay.access.list_devices(dir).unwrap().len(), grants.len());
        relay
            .access
            .revoke_device(dir, direct.access.device_id())
            .unwrap();
        assert!(matches!(direct.access.check(dir), Err(Error::Auth)));
        assert_eq!(again.access.list_devices(dir), Err(Error::Auth));
        assert_eq!(recv.audit(), Err(Error::Auth));
        assert_eq!(
            relay.access.list_devices(dir).unwrap().len(),
            grants.len() - 1
        );
    }
}
