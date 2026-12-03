//! How Needle's connections are encrypted, for the apps' Settings: whether each server agreed
//! post-quantum encryption in its last handshake (see `needle_core::tls`).
use crate::Needle;

#[derive(Clone, uniffi::Record)]
pub struct ConnectionSecurity {
    /// The host name (or address) Needle connected to.
    pub host: String,
    /// The key exchange used ML-KEM (the hybrid X25519MLKEM768).
    pub post_quantum: bool,
    /// The key exchange, such as "X25519MLKEM768", "X25519", or "TLS 1.2".
    pub group: String,
    /// When (Unix seconds).
    pub at: i64,
    /// The line to show: "Post-quantum encrypted", or "Normal encryption: the server does
    /// not offer post-quantum yet".
    pub line: String,
}

fn record(s: needle_core::tls::Security) -> ConnectionSecurity {
    ConnectionSecurity {
        line: s.line().to_string(),
        host: s.host,
        post_quantum: s.post_quantum,
        group: s.group,
        at: s.at,
    }
}

#[uniffi::export]
impl Needle {
    /// What `host` agreed in its last handshake since Needle started; none when Needle has
    /// not connected to it.
    pub fn connection_security(&self, host: String) -> Option<ConnectionSecurity> {
        needle_core::tls::connection_security(&host).map(record)
    }

    /// Every host Needle made an HTTPS connection to since it started, by name.
    pub fn connections_security(&self) -> Vec<ConnectionSecurity> {
        needle_core::tls::connections().into_iter().map(record).collect()
    }

    /// All connections in one line, for a "Connections" row in Settings › Online services.
    pub fn connections_summary(&self) -> String {
        needle_core::tls::summary()
    }

    /// The line for a music server at `address`: "Not encrypted…" for http://, else what its
    /// last handshake agreed, or "Not connected yet since Needle started".
    pub fn connection_line(&self, address: String) -> String {
        needle_core::tls::line_for_url(&address).to_string()
    }
}
