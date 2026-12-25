//! Server discovery and device-local, non-secret connection preferences.
//! Match the Go client's discovery order. Never persist an unverified input
//! or derive a network endpoint from a workspace or a server response.
use crate::{
    atomic_file,
    legacy_history::{Directory, MISSING},
};
use idna::uts46::{AsciiDenyList, DnsLength, Hyphens, Uts46};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv6Addr},
    path::Path,
};

const HTTPS: u16 = 443;
const NATIVE: u16 = 8743;
const FILE: &str = "sync-preferences.json";
const LIMIT: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endpoint {
    /// Canonical origin including the port, even on 443.
    pub address: String,
    /// ASCII hostname or literal IP, without IPv6 brackets, for DNS and TLS.
    pub host: String,
    pub port: u16,
    pub tunnel: bool,
}

fn port(s: &str) -> Result<u16, ()> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    s.parse().ok().filter(|&n| n != 0).ok_or(())
}

fn authority(input: &str) -> Result<(String, Option<u16>), ()> {
    let input = input.trim();
    if input.is_empty()
        || input.len() > 4096
        || input.contains(['?', '#', '@', '%', '\\'])
        || input.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(());
    }
    // A bare IPv6 literal has no port. In a URL or with an explicit port it
    // must use brackets, so a last hextet cannot be mistaken for a port.
    if let Ok(ip) = input.parse::<Ipv6Addr>() {
        return Ok((ip.to_string(), None));
    }
    let raw = match input.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err(()),
        None => input,
    };
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    if raw.is_empty() || raw.contains('/') {
        return Err(());
    }
    if let Some(raw) = raw.strip_prefix('[') {
        let (host, suffix) = raw.split_once(']').ok_or(())?;
        let ip = host.parse::<Ipv6Addr>().map_err(|_| ())?;
        let n = if suffix.is_empty() {
            None
        } else {
            Some(port(suffix.strip_prefix(':').ok_or(())?)?)
        };
        return Ok((ip.to_string(), n));
    }
    let (host, n) = match raw.split_once(':') {
        Some((host, digits)) => (host, Some(port(digits)?)),
        None => (raw, None),
    };
    let ascii = Uts46::new()
        .to_ascii(
            host.as_bytes(),
            AsciiDenyList::STD3,
            Hyphens::Check,
            DnsLength::VerifyAllowRootDot,
        )
        .map_err(|_| ())?;
    let host = ascii.strip_suffix('.').unwrap_or(&ascii);
    if host.is_empty() {
        return Err(());
    }
    Ok((host.to_owned(), n))
}

pub fn endpoints(input: &str) -> Result<Vec<Endpoint>, ()> {
    let (host, explicit) = authority(input)?;
    let bracketed = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let at = |port: u16, tunnel| Endpoint {
        address: format!("https://{bracketed}:{port}"),
        host: host.clone(),
        port,
        tunnel,
    };
    if let Some(p) = explicit {
        return Ok(vec![at(p, p == HTTPS), at(p, p != HTTPS)]);
    }
    let local = host.parse::<IpAddr>().is_ok() || !host.contains('.') || host.ends_with(".local");
    let mut routes = vec![at(HTTPS, true), at(HTTPS, false), at(NATIVE, false)];
    if local {
        routes.rotate_right(1);
    }
    Ok(routes)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    pub address: String,
    pub strict: bool,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    address: String,
    // Preserve a previously required origin when another server is used.
    required: BTreeSet<String>,
}

fn canonical(origin: &str) -> bool {
    endpoints(origin).is_ok_and(|routes| routes[0].address == origin)
}

fn settings(dir: &Path) -> Result<(Settings, Option<[u8; 32]>), ()> {
    let raw = match Directory::root(dir).and_then(|d| d.bytes(FILE.as_ref(), LIMIT)) {
        Ok(raw) => raw,
        Err(MISSING) => return Ok((Settings::default(), None)),
        Err(_) => return Err(()),
    };
    let data: Settings = serde_json::from_slice(&raw).map_err(|_| ())?;
    if !canonical(&data.address) || !data.required.iter().all(|origin| canonical(origin)) {
        return Err(());
    }
    Ok((data, Some(Sha256::digest(&raw).into())))
}

impl Prefs {
    /// UI hint only. Enrollment must read the policy with configured().
    pub fn load(dir: &Path) -> Self {
        let Ok((data, _)) = settings(dir) else {
            return Self::default();
        };
        Self {
            strict: data.required.contains(&data.address),
            address: data.address,
        }
    }

    /// Keep a previously required exchange on the same origin. A different
    /// port on the same bare hostname might be a different service.
    pub fn configured(dir: &Path, input: &str) -> Result<(Vec<Endpoint>, bool), ()> {
        let routes = endpoints(input)?;
        let (data, _) = settings(dir)?;
        let mut strict = Vec::new();
        for route in &routes {
            if data.required.contains(&route.address)
                && !strict.iter().any(|r: &Endpoint| r.address == route.address)
            {
                strict.extend(endpoints(&route.address)?);
            }
        }
        Ok(if strict.is_empty() {
            (routes, false)
        } else {
            (strict, true)
        })
    }

    /// Only call after authentication, with an explicit normalized origin.
    pub fn save(&self, dir: &Path) -> Result<(), ()> {
        self.update(dir, true)
    }

    /// A login completing after a policy change in another window must
    /// never silently turn off that requirement.
    pub fn confirm(&self, dir: &Path) -> Result<(), ()> {
        self.update(dir, false)
    }

    fn update(&self, dir: &Path, allow_relax: bool) -> Result<(), ()> {
        if !canonical(&self.address) {
            return Err(());
        }
        let (mut data, digest) = settings(dir)?;
        let changed = if self.strict {
            data.required.insert(self.address.clone())
        } else {
            if !allow_relax && data.required.contains(&self.address) {
                return Err(());
            }
            data.required.remove(&self.address)
        };
        if !changed && self.address == data.address {
            return Ok(());
        }
        data.address.clone_from(&self.address);
        let raw = serde_json::to_vec(&data).map_err(|_| ())?;
        atomic_file::write_limited(&dir.join(FILE), &raw, digest, LIMIT).map_err(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn go_discovery_order_and_normalized_authority() {
        for (input, host, port, tunnel, count) in [
            ("sync.Example.net", "sync.example.net", 443, true, 3),
            (
                "https://sync.example.net/",
                "sync.example.net",
                443,
                true,
                3,
            ),
            (
                " HTTPS://SYNC.Example.net.:00443/ ",
                "sync.example.net",
                443,
                true,
                2,
            ),
            ("192.168.5.6", "192.168.5.6", 8743, false, 3),
            ("localhost", "localhost", 8743, false, 3),
            ("Server.LOCAL", "server.local", 8743, false, 3),
            ("2001:0db8::1", "2001:db8::1", 8743, false, 3),
            ("https://[::1]:444/", "::1", 444, false, 2),
            ("example.net:443", "example.net", 443, true, 2),
            ("пример.рф", "xn--e1afmkfd.xn--p1ai", 443, true, 3),
        ] {
            let got = endpoints(input).unwrap();
            assert_eq!(got.len(), count, "{input}");
            assert_eq!(got[0].host, host);
            assert_eq!(got[0].port, port);
            assert_eq!(got[0].tunnel, tunnel);
            let order: Vec<_> = got.iter().map(|r| (r.port, r.tunnel)).collect();
            let expected = if count == 2 {
                vec![(port, tunnel), (port, !tunnel)]
            } else if tunnel {
                vec![(443, true), (443, false), (8743, false)]
            } else {
                vec![(8743, false), (443, true), (443, false)]
            };
            assert_eq!(order, expected, "{input}");
            assert!(got.iter().all(|route| canonical(&route.address)));
        }
        assert_eq!(
            endpoints("2001:db8::1").unwrap()[0].address,
            "https://[2001:db8::1]:8743"
        );
        assert_eq!(
            endpoints("example.net").unwrap()[0].address,
            "https://example.net:443"
        );
    }

    #[test]
    fn invalid_inputs_never_yield_a_request_or_get_saved() {
        let dir = tempfile::tempdir().unwrap();
        for input in [
            "",
            "http://example.net",
            "https://example.net:0",
            "example.net:65536",
            "user@example.net",
            "example.net:abcd",
            "example.net:",
            "example.net/start",
            "example.net#",
            "example.net?",
            "https://::1",
            "https://%65xample.net",
            "bad host",
            "https://",
            "https://bad//",
            "https://user:pass@example.org",
            "[::1]junk",
            "[::1]:",
            "[::1]:+80",
            "[host]",
            "name:23:46",
            "bad..name",
            ".",
            ".site",
            "sync\nserver",
            "a\\b",
            "site/+path",
            "host／path",
        ] {
            assert!(endpoints(input).is_err(), "{input:?}");
            let prefs = Prefs {
                address: input.to_owned(),
                strict: false,
            };
            assert!(prefs.save(dir.path()).is_err());
        }
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn restart_remembers_only_confirmed_origins_and_restricts_discovery_by_port() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let first = Prefs {
            address: "https://example.org:8743".into(),
            strict: true,
        };
        let second = Prefs {
            address: "https://[::1]:443".into(),
            strict: false,
        };
        assert_eq!(Prefs::load(dir.path()), Prefs::default());
        first.save(dir.path()).unwrap();
        assert_eq!(Prefs::load(dir.path()), first);
        second.save(dir.path()).unwrap();
        assert_eq!(Prefs::load(dir.path()), second);
        assert_eq!(Prefs::load(other.path()), Prefs::default());
        assert_eq!(
            fs::read_to_string(dir.path().join(FILE)).unwrap(),
            r#"{"address":"https://[::1]:443","required":["https://example.org:8743"]}"#
        );
        let (routes, strict) = Prefs::configured(dir.path(), "Example.org").unwrap();
        assert!(strict);
        assert_eq!(routes, endpoints(&first.address).unwrap());
        assert!(!Prefs::configured(dir.path(), "example.org:443").unwrap().1);
        let relaxed = Prefs {
            strict: false,
            ..first
        };
        assert!(relaxed.confirm(dir.path()).is_err());
        assert!(Prefs::configured(dir.path(), &relaxed.address).unwrap().1);
        relaxed.save(dir.path()).unwrap();
        assert_eq!(Prefs::load(dir.path()), relaxed);
        assert_eq!(
            Prefs::configured(dir.path(), "example.org").unwrap(),
            (endpoints("example.org").unwrap(), false)
        );
    }

    #[test]
    fn corrupt_preferences_never_downgrade_required_transport() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        for bad in [
            r#"{"address":"https://test:443","required":["http://test"]}"#,
            r#"{"address":"https://test:443","required":[],"token":"no"}"#,
            "not json",
        ] {
            fs::write(&file, bad).unwrap();
            assert_eq!(Prefs::load(dir.path()), Prefs::default());
            assert!(Prefs::configured(dir.path(), "test").is_err());
            assert!(
                Prefs {
                    address: "https://test:443".into(),
                    strict: false
                }
                .save(dir.path())
                .is_err()
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), bad);
        }
    }
}
