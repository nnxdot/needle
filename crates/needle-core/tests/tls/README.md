# Test TLS files (tests only)

`root.pem` is a test root; `cert.pem` (with `key.pem`) is a server certificate it signed for
`pq.needle.test`, `classic.needle.test`, `localhost`, and `127.0.0.1`. Made once with openssl
(ECDSA P-256, valid until 2126); the root's own key was not kept. Only `src/tls.rs` tests use
them: Needle never trusts this root outside its tests.
