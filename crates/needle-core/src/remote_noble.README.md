# remote_noble.js

The phone remote page's crypto (see `remote.html`, `remote_crypto.rs`): XChaCha20-Poly1305,
HKDF and SHA-256 from Paul Miller's audited noble libraries (MIT, `remote_noble.LICENSE`):

- `@noble/ciphers` 1.3.0 (audited by Cure53 at 1.0.0, Sep 2024),
  npm integrity `sha512-2I0gnIVPtfnMw9ee9h1dJG7tp81+8Ob3OJb3Mv37rx5L40/b0i7djjCVvGOVqc9AEIQyvyu1i6ypKdFw8R8gQw==`
- `@noble/hashes` 1.8.0 (audited by Cure53 at 1.0.0, Jan 2022),
  npm integrity `sha512-jCs9ldd7NwzpgXDIf6P3+NrHh9/sD6CQdxHyjQI+h/6rDNo88ypBxxz45UDuZHz9r3tNz7N/VInSVoVdtXEI4A==`

Bundled unchanged with esbuild 0.28.2, from this entry file:

```js
import { xchacha20poly1305 } from "@noble/ciphers/chacha";
import { hkdf } from "@noble/hashes/hkdf";
import { sha256 } from "@noble/hashes/sha2";
self.NeedleCrypto = { xchacha20poly1305, hkdf, sha256 };
```

`npx esbuild entry.mjs --bundle --minify --format=iife --target=es2019 --legal-comments=inline --outfile=remote_noble.js`

SHA-256 of the result: `f1af247f28f79cd81aa525d7d32ecb39db36eb695f878cade02a62fabe19fffd`.
