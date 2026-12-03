"""Regenerate THIRD-PARTY-NOTICES.md and third-party/licenses.txt from Cargo.lock.

Run from the repository root: python scripts/third_party.py
Also copies the original .crate archive of every MPL-licensed dependency into
third-party/sources/, as the MPL asks for source availability.
"""
import glob
import json
import os
import shutil
import subprocess

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
cargo_home = os.environ.get("CARGO_HOME", os.path.join(os.path.expanduser("~"), ".cargo"))
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"],
    cwd=root))

packages = sorted(
    (p for p in meta["packages"]
     if (p.get("source") and p["source"].startswith("registry")) or "third-party" in p["manifest_path"]),
    key=lambda p: (p["name"].lower(), p["version"]))

def registry_dir(name, version):
    hits = glob.glob(os.path.join(cargo_home, "registry", "src", "*", f"{name}-{version}"))
    return hits[0] if hits else None

def crate_archive(name, version):
    hits = glob.glob(os.path.join(cargo_home, "registry", "cache", "*", f"{name}-{version}.crate"))
    return hits[0] if hits else None

rows, texts, mpl = [], [], []
for p in packages:
    name, version = p["name"], p["version"]
    license = p.get("license") or ("See " + p["license_file"] if p.get("license_file") else "Unspecified")
    patched = "third-party" in p["manifest_path"]
    note = " (patched copy in third-party/patched)" if patched else ""
    rows.append(f"| {name}-{version}{note} | {license} | [crates.io](https://crates.io/crates/{name}/{version}) |")
    folder = os.path.dirname(p["manifest_path"]) or registry_dir(name, version)
    if folder and os.path.isdir(folder):
        for entry in sorted(os.listdir(folder)):
            upper = entry.upper()
            if upper.startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")) and os.path.isfile(os.path.join(folder, entry)):
                with open(os.path.join(folder, entry), encoding="utf-8", errors="replace") as f:
                    texts.append("=" * 72 + f"\n{name}-{version} / {entry}\n" + "=" * 72 + "\n" + f.read().strip() + "\n\n")
    # rquickjs-sys keeps the licence of the C engine it builds (QuickJS-ng) in its folder.
    vendored = os.path.join(folder or "", "quickjs", "LICENSE")
    if name == "rquickjs-sys" and os.path.isfile(vendored):
        with open(vendored, encoding="utf-8", errors="replace") as f:
            texts.append("=" * 72 + f"\n{name}-{version} / quickjs/LICENSE (QuickJS-ng)\n" + "=" * 72 + "\n" + f.read().strip() + "\n\n")
    if "MPL" in license:
        mpl.append((name, version))

header = """# Third-party notices

Needle uses the packages below. This conservative Cargo inventory includes runtime, build, and development dependencies for the Windows resolution. Each retains its own license. Exact versions are locked in Cargo.lock. Regenerate this file with `python scripts/third_party.py`.

Bundled license texts are in `third-party/licenses.txt`. Original, unmodified MPL-2.0 crate source archives are in `third-party/sources/`; they can also be obtained from each linked crates.io release. Needle's application source does not modify these dependencies, with two exceptions. `third-party/patched/gpui-0.2.2/` is the published gpui 0.2.2 crate (Apache-2.0) with two blend-state lines in `src/platform/windows/directx_renderer.rs` changed so soft edges blend correctly on see-through windows, and two float literals typed in `src/taffy.rs`. `third-party/patched/opus-decoder-0.1.1/` is the published opus-decoder 0.1.1 crate with its O(n²) MDCT DFT replaced by a `rustfft` transform (`src/celt/kiss_fft.rs`), its tests and dev-dependencies removed, and upstream license files added. Cargo uses both through `[patch.crates-io]`.

## Components that are not Cargo packages

- **ONNX Runtime** (MIT License, Copyright (c) Microsoft Corporation) is linked into Needle through the `ort` crate, which downloads Microsoft's prebuilt runtime at build time. It runs the stem-separation model.
- **HT-Demucs** stem-separation model (MIT License, Copyright (c) Meta Platforms, Inc. and affiliates; Rouard, Massa and Défossez, "Hybrid Transformers for Music Source Separation", ICASSP 2023), in the ONNX export published by StemSplit at huggingface.co/StemSplitio/htdemucs-onnx (MIT). It is not included in the package; Needle downloads it when you first split a song.
- **Fraunces** typeface (72pt Soft SemiBold and Bold; SIL Open Font License 1.1, Copyright 2018 The Fraunces Project Authors, github.com/undercasetype/Fraunces) is built into Needle for titles. Its license text is at the end of `third-party/licenses.txt`.
- **FFmpeg** 7.1.1 (GNU LGPL 2.1 or later; Copyright the FFmpeg developers, ffmpeg.org) is shipped as `needle-ffmpeg.exe`, a separate program Needle runs to decode Dolby Digital and Dolby Digital Plus (Atmos) music. It is built with only the MP4 reader, the AC-3 and E-AC-3 decoders, and audio resampling, and with no GPL or version-3 parts, by `scripts/build-ffmpeg.sh` from the unmodified release `ffmpeg-7.1.1.tar.xz` (SHA-256 733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1, from ffmpeg.org/releases). Its license is `third-party/ffmpeg/COPYING.LGPLv2.1`; the source release is also published with each Needle release. Dolby, Dolby Atmos, and Dolby Digital Plus are trademarks of Dolby Laboratories.
- **Title and text fonts** built into Needle 2.0, each under the SIL Open Font License 1.1, from Google Fonts (`scripts/fetch-fonts.py`): Roboto Condensed (shown as Poster), Instrument Serif, DM Serif Display, Space Grotesk, Bricolage Grotesque, Outfit, Inter, Atkinson Hyperlegible, Lexend, and IBM Plex Mono. Each family's license text, with its copyright, is in `assets/fonts/<name>-OFL.txt`.
- **QuickJS-ng** (MIT License, Copyright the QuickJS-ng authors, Fabrice Bellard and Charlie Gordon; github.com/quickjs-ng/quickjs) is the JavaScript engine for plugins, built into Needle from the C source vendored in the `rquickjs-sys` crate. Its license text is in `third-party/licenses.txt` under rquickjs-sys.
- **noble-ciphers** 1.3.0 and **noble-hashes** 1.8.0 (MIT License, Copyright (c) 2022 Paul Miller, paulmillr.com; noble-ciphers also Copyright (c) 2016 Thomas Pornin) are bundled into the phone remote's page for its encryption (XChaCha20-Poly1305, HKDF, SHA-256), as `crates/needle-core/src/remote_noble.js`. Their license texts are in `crates/needle-core/src/remote_noble.LICENSE` and at the end of `third-party/licenses.txt`.
- **Online services** used only when you turn them on: MusicBrainz, the Cover Art Archive, AcoustID, LRCLIB (lyrics), Wikidata and Wikimedia Commons (artist photos; each image keeps its own Commons license), Last.fm, and ListenBrainz.

| Package | License | Source release |
|---|---|---|
"""
with open(os.path.join(root, "THIRD-PARTY-NOTICES.md"), "w", encoding="utf-8", newline="\n") as f:
    f.write(header + "\n".join(rows) + "\n")
os.makedirs(os.path.join(root, "third-party", "sources"), exist_ok=True)
with open(os.path.join(root, "third-party", "licenses.txt"), "w", encoding="utf-8", newline="\n") as f:
    f.write("".join(texts))
    with open(os.path.join(root, "crates", "needle", "fonts", "Fraunces-OFL.txt"), encoding="utf-8") as font_license:
        f.write("\n\n==== Fraunces typeface (SIL Open Font License 1.1) ====\n\n" + font_license.read())
    with open(os.path.join(root, "crates", "needle-core", "src", "remote_noble.LICENSE"), encoding="utf-8") as noble:
        f.write("\n\n==== noble-ciphers and noble-hashes (MIT), in the phone remote's page ====\n\n" + noble.read())
wanted = set()
for name, version in mpl:
    archive = crate_archive(name, version)
    if archive:
        target = os.path.join(root, "third-party", "sources", os.path.basename(archive))
        wanted.add(os.path.basename(archive))
        if not os.path.exists(target):
            shutil.copy2(archive, target)
    else:
        print(f"warning: no .crate archive found for MPL package {name}-{version}")
for existing in os.listdir(os.path.join(root, "third-party", "sources")):
    if existing.endswith(".crate") and existing not in wanted:
        os.remove(os.path.join(root, "third-party", "sources", existing))
print(f"{len(rows)} packages, {len(texts)} license texts, {len(mpl)} MPL source archives")
