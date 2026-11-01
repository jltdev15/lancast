use anyhow::{Context, Result, bail};
use lancast_storage::{private_write, protect_dir, protect_file};
use rustls::{
    ClientConfig, DigitallySignedStruct, ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    net::{IpAddr, SocketAddrV4},
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::{
    net::{TcpSocket, TcpStream},
    time::{Duration, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};

pub struct Identity {
    pub fingerprint: String,
    pub server: Arc<ServerConfig>,
}
pub fn fingerprint(cert: &[u8]) -> String {
    hex::encode_upper(Sha256::digest(cert))
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c))
        .collect::<Vec<_>>()
        .join(" ")
}
impl Identity {
    pub fn load(dir: &Path) -> Result<Self> {
        protect_dir(dir)?;
        let cert_path = dir.join("host-cert.der");
        let key_path = dir.join("host-key.der");
        if cert_path.exists() != key_path.exists() {
            bail!(
                "The host identity is incomplete. Restore its protected backup or reprovision deliberately; LANCast will not replace an existing identity."
            );
        }
        if !cert_path.exists() && !key_path.exists() {
            let key = rcgen::generate_simple_self_signed(vec!["lancast.local".into()])?;
            private_write(&key_path, &key.signing_key.serialize_der())?;
            private_write(&cert_path, key.cert.der().as_ref())?;
        }
        protect_file(&key_path)?;
        protect_file(&cert_path)?;
        let cert=fs::read(cert_path).context("The host identity is incomplete. Restore its protected backup or reprovision deliberately.")?;
        let key = fs::read(key_path)?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert.clone())],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
            )?;
        config.alpn_protocols = vec![b"lancast/2".to_vec()];
        Ok(Self {
            fingerprint: fingerprint(&cert),
            server: Arc::new(config),
        })
    }
}
/// A probe inspects a certificate without authorizing any application messages.
/// Its connection is closed after the TLS handshake; join always reconnects with a pin.
#[derive(Debug)]
struct Verifier {
    expected: Option<String>,
    observed: Arc<Mutex<Option<String>>>,
}
impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let fp = fingerprint(cert.as_ref());
        if let Some(expected) = &self.expected
            && expected != &fp
        {
            return Err(rustls::Error::General(
                "The host certificate changed. Compare its fingerprint and approve it explicitly."
                    .into(),
            ));
        }
        *self
            .observed
            .lock()
            .map_err(|_| rustls::Error::General("Identity lock failed".into()))? = Some(fp);
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            m,
            c,
            s,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            m,
            c,
            s,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}
async fn tls(
    scope: &lancast_core::scope::LanScope,
    address: SocketAddrV4,
    pin: Option<String>,
    observed: Arc<Mutex<Option<String>>>,
) -> Result<TlsStream<TcpStream>> {
    if !scope.contains(*address.ip()) || !crate::still_present(scope) {
        bail!("The selected LAN adapter is unavailable or the address is outside its subnet.");
    }
    let socket = TcpSocket::new_v4()?;
    crate::bind_interface(&socket, scope)?;
    socket.bind(SocketAddrV4::new(scope.address, 0).into())?;
    let tcp = timeout(Duration::from_secs(5), socket.connect(address.into()))
        .await
        .context("Connection timed out. Check the LAN address and firewall.")??;
    if tcp.local_addr()?.ip() != IpAddr::V4(scope.address) {
        bail!("Connection used an unexpected adapter.");
    }
    tcp.set_nodelay(true)?;
    let mut config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Verifier {
                expected: pin,
                observed,
            }))
            .with_no_client_auth();
    config.alpn_protocols = vec![b"lancast/2".to_vec()];
    Ok(timeout(
        Duration::from_secs(5),
        TlsConnector::from(Arc::new(config)).connect(ServerName::try_from("lancast.local")?, tcp),
    )
    .await
    .context("The encrypted handshake timed out.")??)
}
pub async fn inspect(
    scope: &lancast_core::scope::LanScope,
    address: SocketAddrV4,
) -> Result<String> {
    let observed = Arc::new(Mutex::new(None));
    let stream = tls(scope, address, None, observed.clone()).await?;
    drop(stream);
    let fp = observed
        .lock()
        .map_err(|_| anyhow::anyhow!("Identity lock failed"))?
        .clone()
        .context("The host did not present a certificate.")?;
    Ok(fp)
}
pub async fn connect(
    scope: &lancast_core::scope::LanScope,
    address: SocketAddrV4,
    pin: String,
) -> Result<TlsStream<TcpStream>> {
    tls(scope, address, Some(pin), Arc::new(Mutex::new(None))).await
}

#[cfg(test)]
mod storage_identity_tests {
    use super::*;
    #[test]
    fn incomplete_or_corrupt_identity_is_never_replaced() {
        let dir = std::env::temp_dir().join(format!("lancast-identity-{}", uuid::Uuid::new_v4()));
        protect_dir(&dir).unwrap();
        private_write(&dir.join("host-key.der"), b"existing private material").unwrap();
        assert!(
            Identity::load(&dir)
                .err()
                .unwrap()
                .to_string()
                .contains("incomplete")
        );
        assert!(!dir.join("host-cert.der").exists());
        private_write(&dir.join("host-cert.der"), b"corrupt certificate").unwrap();
        assert!(Identity::load(&dir).is_err());
        assert_eq!(
            fs::read(dir.join("host-key.der")).unwrap(),
            b"existing private material"
        );
        assert_eq!(
            fs::read(dir.join("host-cert.der")).unwrap(),
            b"corrupt certificate"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
