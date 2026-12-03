//! HTTPS for every connection Needle makes: one TLS setup for all of them.
//!
//! The key exchange offers the hybrid X25519MLKEM768 first (X25519 together with ML-KEM-768,
//! FIPS 203), so a server that knows it agrees a key that stays safe even if one of the two is
//! broken later, by a quantum computer or by new maths. A server that does not know it yet
//! answers with plain X25519 in the same round trip, and works as before. The certificates are
//! checked against the same root list as before (Mozilla's, from `webpki-roots`).
//!
//! What each server agreed is noted per host name, from the handshake itself (rustls tells its
//! session store which group the server chose), so the apps can show it with no extra
//! connection: see [`connection_security`] and [`connections`].
use rustls::{
    ClientConfig, NamedGroup, RootCertStore,
    client::{
        ClientSessionMemoryCache, ClientSessionStore, Resumption, Tls12ClientSessionValue,
        Tls13ClientSessionValue,
    },
    crypto::CryptoProvider,
    pki_types::{CertificateDer, ServerName},
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex},
};

/// The crypto Needle's connections use: aws-lc-rs, with the post-quantum hybrid first.
pub fn provider() -> Arc<CryptoProvider> {
    static PROVIDER: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| {
        use rustls::crypto::aws_lc_rs::{default_provider, kx_group};
        Arc::new(CryptoProvider {
            kx_groups: vec![
                kx_group::X25519MLKEM768,
                kx_group::X25519,
                kx_group::SECP256R1,
                kx_group::SECP384R1,
            ],
            ..default_provider()
        })
    });
    PROVIDER.clone()
}

/// The TLS setup of every HTTPS client, with `extra` root certificates (tests only).
fn config_with(extra: &[CertificateDer<'static>]) -> ClientConfig {
    // Also the process-wide default, so a client made some other way still uses this crypto
    // (only the first call sets it; later ones find it set).
    let _ = CryptoProvider::install_default((*provider()).clone());
    let mut roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    for cert in extra {
        let _ = roots.add(cert.clone());
    }
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs has TLS 1.2 and 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.resumption = Resumption::store(STORE.clone());
    // reqwest sets these itself only for a TLS setup it makes.
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    config
}

/// Needle's TLS setup, for a connection made without reqwest.
pub fn config() -> ClientConfig {
    config_with(&[])
}

/// A blocking HTTPS client builder with Needle's TLS setup. Every reqwest client in Needle
/// starts here (clippy.toml refuses the others).
#[allow(clippy::disallowed_methods)]
pub fn client_builder() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder().use_preconfigured_tls(config())
}

/// A client with default settings, as `reqwest::blocking::Client::new()` made.
pub fn client() -> reqwest::blocking::Client {
    client_builder()
        .build()
        .expect("a client with Needle's TLS setup")
}

/// Tests: a client that also trusts `cert` (a test server's own certificate).
#[allow(clippy::disallowed_methods)]
pub fn client_builder_trusting(cert: CertificateDer<'static>) -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder().use_preconfigured_tls(config_with(&[cert]))
}

/// What one server agreed in its last handshake.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Security {
    /// The host name (or address) Needle connected to.
    pub host: String,
    /// The key exchange used ML-KEM (the hybrid X25519MLKEM768).
    pub post_quantum: bool,
    /// The key exchange, such as "X25519MLKEM768", "X25519", or "TLS 1.2".
    pub group: String,
    /// When (Unix seconds).
    pub at: i64,
}

impl Security {
    /// One short line for the apps.
    pub fn line(&self) -> &'static str {
        if self.post_quantum {
            POST_QUANTUM_LINE
        } else {
            NORMAL_LINE
        }
    }
}

pub const POST_QUANTUM_LINE: &str = "Post-quantum encrypted";
pub const NORMAL_LINE: &str = "Normal encryption: the server does not offer post-quantum yet";
pub const PLAIN_LINE: &str = "Not encrypted: the address starts with http://";
pub const UNKNOWN_LINE: &str = "Not connected yet since Needle started";

static SEEN: Mutex<BTreeMap<String, Security>> = Mutex::new(BTreeMap::new());
const MAX_HOSTS: usize = 256;

fn note(server: &ServerName<'_>, group: Option<NamedGroup>) {
    let group = group.map_or_else(|| "TLS 1.2".to_string(), |g| format!("{g:?}"));
    let security = Security {
        host: server.to_str().to_ascii_lowercase(),
        // X25519MLKEM768, and any other ML-KEM group a later provider may add.
        post_quantum: group.to_ascii_uppercase().contains("MLKEM"),
        group,
        at: chrono::Utc::now().timestamp(),
    };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() >= MAX_HOSTS && !seen.contains_key(&security.host) {
        // The longest unused host goes, so the list stays small.
        if let Some(oldest) = seen
            .values()
            .min_by_key(|s| s.at)
            .map(|s| s.host.clone())
        {
            seen.remove(&oldest);
        }
    }
    seen.insert(security.host.clone(), security);
}

/// What `host` agreed in its last handshake since Needle started, if Needle connected to it.
pub fn connection_security(host: &str) -> Option<Security> {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    SEEN.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&host.to_ascii_lowercase())
        .cloned()
}

/// Every host Needle made an HTTPS connection to since it started, by name.
pub fn connections() -> Vec<Security> {
    SEEN.lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .cloned()
        .collect()
}

/// The line for a server at `url` (a music server's address): not encrypted for http://,
/// else what its last handshake agreed.
pub fn line_for_url(url: &str) -> &'static str {
    let Ok(parsed) = reqwest::Url::parse(url.trim()) else {
        return UNKNOWN_LINE;
    };
    if parsed.scheme() == "http" {
        return PLAIN_LINE;
    }
    parsed
        .host_str()
        .and_then(connection_security)
        .map_or(UNKNOWN_LINE, |s| s.line())
}

/// All connections in one line, for Settings: how many of the servers Needle talked to agreed
/// post-quantum encryption.
pub fn summary() -> String {
    let all = connections();
    let pq = all.iter().filter(|s| s.post_quantum).count();
    match (pq, all.len()) {
        (_, 0) => "Needle offers post-quantum encryption to every server.".into(),
        (pq, total) if pq == total => format!(
            "Post-quantum encrypted: all {total} server{} Needle talked to.",
            if total == 1 { "" } else { "s" }
        ),
        (0, total) => format!(
            "Normal encryption: none of the {total} server{} Needle talked to offers post-quantum yet.",
            if total == 1 { "" } else { "s" }
        ),
        (pq, total) => format!(
            "Post-quantum encrypted: {pq} of {total} servers. The others do not offer it yet."
        ),
    }
}

/// The session store all of Needle's connections share: rustls's own memory cache, which also
/// notes each server's choice of key exchange.
static STORE: LazyLock<Arc<Recorder>> = LazyLock::new(|| {
    Arc::new(Recorder {
        inner: ClientSessionMemoryCache::new(256),
    })
});

#[derive(Debug)]
struct Recorder {
    inner: ClientSessionMemoryCache,
}

impl ClientSessionStore for Recorder {
    // rustls calls this in every TLS 1.3 handshake, once the server has chosen its group.
    fn set_kx_hint(&self, server_name: ServerName<'static>, group: NamedGroup) {
        note(&server_name, Some(group));
        self.inner.set_kx_hint(server_name, group);
    }

    fn kx_hint(&self, server_name: &ServerName<'_>) -> Option<NamedGroup> {
        self.inner.kx_hint(server_name)
    }

    // A TLS 1.2 session (never post-quantum). A TLS 1.2 server that keeps no sessions is not
    // noted at all, and shows as not connected yet.
    fn set_tls12_session(&self, server_name: ServerName<'static>, value: Tls12ClientSessionValue) {
        note(&server_name, None);
        self.inner.set_tls12_session(server_name, value);
    }

    fn tls12_session(&self, server_name: &ServerName<'_>) -> Option<Tls12ClientSessionValue> {
        self.inner.tls12_session(server_name)
    }

    fn remove_tls12_session(&self, server_name: &ServerName<'static>) {
        self.inner.remove_tls12_session(server_name);
    }

    fn insert_tls13_ticket(&self, server_name: ServerName<'static>, value: Tls13ClientSessionValue) {
        self.inner.insert_tls13_ticket(server_name, value);
    }

    fn take_tls13_ticket(&self, server_name: &ServerName<'static>) -> Option<Tls13ClientSessionValue> {
        self.inner.take_tls13_ticket(server_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hybrid_comes_first_and_x25519_stays() {
        let groups: Vec<NamedGroup> = provider().kx_groups.iter().map(|g| g.name()).collect();
        assert_eq!(groups[0], NamedGroup::X25519MLKEM768);
        assert_eq!(groups[1], NamedGroup::X25519);
        // The hybrid sends an X25519 share with it, so a server without ML-KEM needs no
        // second round trip.
        let hybrid = provider().kx_groups[0].start().unwrap();
        assert_eq!(hybrid.hybrid_component().map(|(g, _)| g), Some(NamedGroup::X25519));
    }

    #[test]
    fn handshakes_are_noted_per_host() {
        let name = ServerName::try_from("music.example.test").unwrap();
        STORE.set_kx_hint(name.to_owned(), NamedGroup::X25519MLKEM768);
        let seen = connection_security("Music.Example.Test").unwrap();
        assert!(seen.post_quantum);
        assert_eq!(seen.line(), POST_QUANTUM_LINE);
        assert_eq!(line_for_url("https://music.example.test:4533/"), POST_QUANTUM_LINE);
        let old = ServerName::try_from("old.example.test").unwrap();
        STORE.set_kx_hint(old.to_owned(), NamedGroup::X25519);
        assert_eq!(line_for_url("https://old.example.test"), NORMAL_LINE);
        assert_eq!(line_for_url("http://old.example.test"), PLAIN_LINE);
        assert_eq!(line_for_url("https://never.example.test"), UNKNOWN_LINE);
        // The hint still reaches rustls, for the next handshake.
        assert_eq!(STORE.kx_hint(&old), Some(NamedGroup::X25519));
        assert!(connections().iter().any(|s| s.host == "old.example.test" && !s.post_quantum));
    }

    /// A real handshake between rustls's client and server, both on aws-lc-rs: the hybrid is
    /// agreed and noted; a server without it agrees X25519 in the same round trip.
    #[test]
    fn a_real_handshake_agrees_the_hybrid_or_falls_back() {
        use rustls::{ServerConfig, ServerConnection, crypto::aws_lc_rs::kx_group};
        let made = rcgen_like_cert();
        let handshake = |server_groups: Vec<&'static dyn rustls::crypto::SupportedKxGroup>,
                         host: &'static str| {
            let server_provider = CryptoProvider {
                kx_groups: server_groups,
                ..rustls::crypto::aws_lc_rs::default_provider()
            };
            let server = ServerConfig::builder_with_provider(Arc::new(server_provider))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![made.0.clone()], made.1.clone_key())
                .unwrap();
            let client = config_with(std::slice::from_ref(&made.2));
            let mut client = rustls::ClientConnection::new(
                Arc::new(client),
                ServerName::try_from(host).unwrap(),
            )
            .unwrap();
            let mut server = ServerConnection::new(Arc::new(server)).unwrap();
            let mut round_trips = 0;
            while client.is_handshaking() || server.is_handshaking() {
                round_trips += 1;
                assert!(round_trips < 10);
                let mut wire = vec![];
                while client.wants_write() {
                    client.write_tls(&mut wire).unwrap();
                }
                server.read_tls(&mut wire.as_slice()).unwrap();
                server.process_new_packets().unwrap();
                let mut wire = vec![];
                while server.wants_write() {
                    server.write_tls(&mut wire).unwrap();
                }
                client.read_tls(&mut wire.as_slice()).unwrap();
                client.process_new_packets().unwrap();
            }
            (client.negotiated_key_exchange_group().unwrap().name(), round_trips)
        };
        let (group, _) = handshake(
            vec![kx_group::X25519MLKEM768, kx_group::X25519],
            "pq.needle.test",
        );
        assert_eq!(group, NamedGroup::X25519MLKEM768);
        assert!(connection_security("pq.needle.test").unwrap().post_quantum);
        let (group, round_trips) = handshake(vec![kx_group::X25519], "classic.needle.test");
        assert_eq!(group, NamedGroup::X25519);
        assert_eq!(round_trips, 2, "no HelloRetryRequest for an X25519-only server");
        assert_eq!(
            connection_security("classic.needle.test").unwrap().line(),
            NORMAL_LINE
        );
    }

    /// A test server certificate for the names above, its key, and the test root that signed
    /// it (made once with openssl; see tests/tls/README.md).
    fn rcgen_like_cert() -> (
        CertificateDer<'static>,
        rustls::pki_types::PrivateKeyDer<'static>,
        CertificateDer<'static>,
    ) {
        use rustls::pki_types::{PrivateKeyDer, pem::PemObject};
        let cert = CertificateDer::from_pem_slice(include_bytes!("../tests/tls/cert.pem")).unwrap();
        let key = PrivateKeyDer::from_pem_slice(include_bytes!("../tests/tls/key.pem")).unwrap();
        let root = CertificateDer::from_pem_slice(include_bytes!("../tests/tls/root.pem")).unwrap();
        (cert, key, root)
    }
}
