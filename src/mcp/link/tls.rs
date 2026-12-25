//! Self-signed identities live only for one grant. Authenticate the exact
//! certificate from the signed locator and let rustls verify key possession.
use super::{ENDED, UNAVAILABLE, route::hex};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{self, WebPkiSupportedAlgorithms},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    version::TLS13,
};
use sha2::{Digest, Sha256};
use std::{net::Ipv4Addr, sync::Arc};

pub(super) fn server() -> super::Result<(Arc<ServerConfig>, String)> {
    let identity = rcgen::generate_simple_self_signed(vec![Ipv4Addr::LOCALHOST.to_string()])
        .map_err(|_| UNAVAILABLE)?;
    let cert = identity.cert.der().clone();
    let pin = hex(&Sha256::digest(cert.as_ref()));
    let key = PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
    let config =
        ServerConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])
            .map_err(|_| UNAVAILABLE)?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .map_err(|_| UNAVAILABLE)?;
    Ok((Arc::new(config), pin))
}

pub(super) fn client(pin: String) -> super::Result<ClientConnection> {
    let provider = crypto::aws_lc_rs::default_provider();
    let verifier = Pinned(pin, provider.signature_verification_algorithms);
    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&TLS13])
        .map_err(|_| ENDED)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    ClientConnection::new(
        Arc::new(config),
        ServerName::IpAddress(Ipv4Addr::LOCALHOST.into()),
    )
    .map_err(|_| ENDED)
}

#[derive(Debug)]
struct Pinned(String, WebPkiSupportedAlgorithms);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if hex(&Sha256::digest(cert.as_ref())) != self.0 {
            return Err(rustls::Error::General("wrong MCP certificate".into()));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        m: &[u8],
        cert: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls12_signature(m, cert, s, &self.1)
    }

    fn verify_tls13_signature(
        &self,
        m: &[u8],
        cert: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        crypto::verify_tls13_signature(m, cert, s, &self.1)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.supported_schemes()
    }
}
