//! DNS over TLS (RFC 7858) client used for the "Encrypted" DNS mode. Servers are verified by IP address.

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls::{self, pki_types::ServerName};

pub fn tls_config() -> Arc<rustls::ClientConfig> {
    static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CFG.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("tls versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        Arc::new(cfg)
    })
    .clone()
}

/// Sends one DNS message (without the length prefix) and returns the reply message.
pub async fn query(server: IpAddr, server_name: &str, payload: &[u8]) -> Option<Vec<u8>> {
    let work = async {
        let tcp = tokio::net::TcpStream::connect((server, 853)).await.ok()?;
        let connector = tokio_rustls::TlsConnector::from(tls_config());
        let name = if server_name.is_empty() {
            ServerName::IpAddress(server.into())
        } else {
            ServerName::try_from(server_name.to_string()).ok()?
        };
        let mut tls = connector.connect(name, tcp).await.ok()?;
        let mut msg = Vec::with_capacity(payload.len() + 2);
        msg.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        msg.extend_from_slice(payload);
        tls.write_all(&msg).await.ok()?;
        let mut len = [0u8; 2];
        tls.read_exact(&mut len).await.ok()?;
        let mut reply = vec![0u8; u16::from_be_bytes(len) as usize];
        tls.read_exact(&mut reply).await.ok()?;
        Some(reply)
    };
    tokio::time::timeout(Duration::from_secs(5), work).await.ok().flatten()
}
