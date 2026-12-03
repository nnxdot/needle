# Test files for signed updates (tests only)

- `test-key.private` / `test-key.public`: a TEST signing key, made with
  `needle-sign new-key`. It is in the repository on purpose, so these files can be made
  again. Needle never trusts it: it is not in `UPDATE_KEYS`, only the tests pass it.
- `other-key.public`: a second test key (its private half was not kept).
- `SHA256SUMS.txt`: a list for a made-up Needle 2.1.2, with the hash of `installer.txt`.
- `SHA256SUMS.txt.sig`: its signature by the test key (`needle-sign sign SHA256SUMS.txt
  --key test-key.private`); `SHA256SUMS.txt.other.sig`: by the other key.

The real release key is never here; see UPDATE-SIGNING.md.
