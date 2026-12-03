# Signed updates

From 2.1.1 on, Needle installs an update by itself only when the release's `SHA256SUMS.txt`
has a valid signature, `SHA256SUMS.txt.sig`, next to it. This covers every self-update: the
Windows installer, the Linux .deb and .rpm, the Mac app, and the Android app (they all go
through `needle_core::update::download`).

- Algorithm: **SLH-DSA-SHA2-256s** (FIPS 205), a hash-based signature. It rests only on
  SHA-256, so it stays safe against quantum computers and new maths on other problems.
  Public key 64 bytes, signature 29,792 bytes. Crate: `fips205` 0.5 (pure Rust; it passes
  NIST's ACVP vectors for this parameter set: key making, signing and checking, pure and
  internal, 66 of 66).
- The signature covers the exact bytes of `SHA256SUMS.txt`, with the FIPS 205 context
  string `needle.nnx.fyi SHA256SUMS.txt v1`. The list names each file with its version, and
  Needle takes only the file for exactly the version it was offered, so an old signed list
  cannot pass for a newer release.
- The public key is compiled into Needle: `UPDATE_KEYS` in
  `crates/needle-core/src/update.rs`. More than one key may be listed (for a key change:
  ship a release that trusts both, then sign with the new one).
- Releases up to **2.1.0** may still come without a signature (`LAST_UNSIGNED`). A signature,
  when there is one, must always be valid. In practice no version older than the running one
  is ever offered, so for 2.1.1 and later every update must be signed.
- The private key never enters the repository. It lives in `%USERPROFILE%\.needle-update-key\`
  (Windows) or `~/.needle-update-key/` (Mac, Linux), file `update-key.private`.

## Once: make the release key

Do this with the owner, on the machine that will sign releases. Not on a build server.

```
cargo run --release -p needle-sign -- new-key
```

It writes `update-key.private` (only your user can read it) and `update-key.public` into
`~/.needle-update-key/`, and prints the public key and the line for `UPDATE_KEYS`. It never
prints the private key. It refuses to overwrite a key that is already there.

1. **Back up `update-key.private` now**, before anything else: on two offline places you
   control (for example two USB sticks kept apart, or a password manager's file vault).
   Lose it, and no Needle that trusts it can be updated by itself again: every user must
   download the next version by hand. Leak it, and someone else can sign updates: then ship a
   release with a new key at once, and remove the old one from `UPDATE_KEYS`.
2. Paste the printed line into `UPDATE_KEYS` in `crates/needle-core/src/update.rs` and commit
   that (the public key only).
3. `cargo test -p needle-core update::` must pass (`the_compiled_keys_are_all_whole_keys`).

**Until a key is in `UPDATE_KEYS`, no release after 2.1.0 can be installed by the updater.**
So the key must be in the first build that is released (2.1.1), or 2.1.1 users must update
the next time by hand.

## Each release

After `SHA256SUMS.txt` is made (it must hold every file of the release, as before) and
before anything is uploaded:

```
cargo run --release -p needle-sign -- sign path/to/SHA256SUMS.txt
cargo run --release -p needle-sign -- verify path/to/SHA256SUMS.txt
```

`sign` writes `SHA256SUMS.txt.sig` next to the list (it takes under a second) and checks it
the way Needle will. `verify` checks it against the keys compiled into `UPDATE_KEYS`. Use
`--key FILE` to sign with a key file somewhere else.

Upload `SHA256SUMS.txt.sig` next to `SHA256SUMS.txt` (`needle-downloads/SHA256SUMS.txt.sig`
on R2, so it is `needle.nnx.fyi/download/SHA256SUMS.txt.sig`). Needle looks for it next to the
list, so the JSON files need no change; a release's assets may also name it as
`{"name": "SHA256SUMS.txt.sig", "browser_download_url": "…"}`.

The live `SHA256SUMS.txt` is shared by every system, and each release puts its new lines on
top of it by hand. **Every change to it needs a new signature**: sign the final list after the
last edit, and upload the list and its `.sig` one right after the other. A Needle that checks
between the two uploads refuses that update (safe) and tries again at its next check. Never
change the list after signing it (no new line, no line-ending change): sign it again instead.

## Tests

`crates/needle-core/tests/update/` holds a test key (`test-key.private` is there on purpose;
Needle never trusts it), a list for a made-up 2.1.2, and its signatures by the test key and by
another key. The tests in `update.rs` check a good signature, a changed list, a changed
signature, a signature by an unknown key, a missing signature on a new version, the 2.1.0
allowance, and a whole download from a local server.
