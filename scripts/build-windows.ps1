param([switch]$SkipChecks)
$ErrorActionPreference = 'Stop'
$workspace = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cargoCommand = Get-Command cargo -ErrorAction SilentlyContinue
$cargoExecutable = if ($cargoCommand) { $cargoCommand.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
if (-not (Test-Path -LiteralPath $cargoExecutable)) { throw 'Install Rust and the Visual Studio C++ build tools first.' }
# Keys built into the app (Last.fm's, fanart.tv's for artists' logos), from a private file outside
# the code, as the Mac and iPhone builds read it: lines such as `export NEEDLE_FANART_KEY=...`.
# Without it, people add their own in Settings.
$keys = Join-Path $env:USERPROFILE '.needle-keys'
if (Test-Path -LiteralPath $keys) {
    foreach ($line in Get-Content -LiteralPath $keys) {
        if ($line -match '^\s*(?:export\s+)?(NEEDLE_[A-Z0-9_]+)=(.*)$') {
            Set-Item -Path "Env:$($Matches[1])" -Value $Matches[2].Trim().Trim('"').Trim("'")
        }
    }
}
Push-Location -LiteralPath $workspace
try {
    if (-not $SkipChecks) {
        & $cargoExecutable fmt --all --check
        if ($LASTEXITCODE) { throw 'Formatting check failed.' }
        & $cargoExecutable test -p needle-core --locked
        if ($LASTEXITCODE) { throw 'Core tests failed.' }
        & $cargoExecutable clippy --workspace --all-targets --locked -- -D warnings
        if ($LASTEXITCODE) { throw 'Clippy failed.' }
    }
    $version = (Select-String -LiteralPath (Join-Path $workspace 'Cargo.toml') -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $workspace 'target' }
    $releaseDir = Join-Path $targetDir 'release'
    & $cargoExecutable build --release -p needle --locked
    if ($LASTEXITCODE) { throw 'Release build failed.' }
    $package = Join-Path $workspace 'dist\Needle'
    New-Item -ItemType Directory -Path $package -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $releaseDir 'needle-desktop.exe') -Destination (Join-Path $package 'Needle.exe')
    Copy-Item -LiteralPath (Join-Path $releaseDir 'needle.exe') -Destination (Join-Path $package 'needle-cli.exe')
    # Needle's FFmpeg, for Dolby Digital (Plus) and Atmos music (scripts/build-ffmpeg.sh).
    $ffmpeg = Join-Path $workspace 'third-party\ffmpeg\needle-ffmpeg.exe'
    if (-not (Test-Path -LiteralPath $ffmpeg)) { throw 'third-party\ffmpeg\needle-ffmpeg.exe is missing. Build it with scripts/build-ffmpeg.sh in MSYS2.' }
    Copy-Item -LiteralPath $ffmpeg -Destination (Join-Path $package 'needle-ffmpeg.exe')
    # Runtime libraries the build placed next to the executables (ONNX Runtime's DirectML).
    Get-ChildItem -Path $releaseDir -Filter '*.dll' | Copy-Item -Destination $package
    foreach ($document in @('README.md','PROPOSAL.md','IMPLEMENTATION.md','VALIDATION.md','THIRD-PARTY-NOTICES.md')) {
        Copy-Item -LiteralPath (Join-Path $workspace $document) -Destination $package
    }
    Copy-Item -LiteralPath (Join-Path $workspace 'layouts') -Destination $package -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $workspace 'third-party') -Destination $package -Recurse -Force
    # Only Windows' own FFmpeg: the Mac's and Android's builds stay out of the Windows package.
    Remove-Item -Recurse -Force -LiteralPath (Join-Path $package 'third-party\ffmpeg\android'), (Join-Path $package 'third-party\ffmpeg\needle-ffmpeg-macos') -ErrorAction SilentlyContinue
    Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $package 'Needle.exe'),(Join-Path $package 'needle-cli.exe') | ForEach-Object { '{0}  {1}' -f $_.Hash, (Split-Path $_.Path -Leaf) } | Set-Content -LiteralPath (Join-Path $package 'SHA256SUMS.txt')
    $zip = Join-Path $workspace "dist\Needle-$version-windows-x64.zip"
    Compress-Archive -LiteralPath $package -DestinationPath $zip -Force
    $artifacts = @($zip)

    # The installer, when Inno Setup is installed (winget install JRSoftware.InnoSetup).
    $iscc = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    $setup = Join-Path $workspace "dist\Needle-Setup-$version.exe"
    if ($iscc) {
        & $iscc "/DAppVersion=$version" "/DSource=$package" (Join-Path $workspace 'packaging\needle.iss')
        if ($LASTEXITCODE) { throw 'Installer build failed.' }
        $artifacts += $setup
    } else {
        Write-Warning 'Inno Setup 6 is not installed, so no installer was made. Install it with: winget install JRSoftware.InnoSetup'
    }

    # The Linux packages, when scripts/build-linux.sh made them: listed and checked alongside.
    foreach ($linux in @("dist/linux/needle_${version}_amd64.deb", "dist/linux/needle-$version-1.x86_64.rpm")) {
        $path = Join-Path $workspace $linux
        if (Test-Path -LiteralPath $path) {
            $artifacts += $path
        } else {
            Write-Warning "$linux is missing, so Linux is left out of this release. Run scripts/build-linux.sh first."
        }
    }

    # SHA256SUMS.txt: Needle's updater installs only a download that matches this list.
    $sums = Join-Path $workspace 'dist\SHA256SUMS.txt'
    Get-FileHash -Algorithm SHA256 -LiteralPath $artifacts | ForEach-Object { '{0}  {1}' -f $_.Hash.ToLower(), (Split-Path $_.Path -Leaf) } | Set-Content -LiteralPath $sums

    # latest.json for needle.nnx.fyi, where Needle checks for updates. Upload the files to the
    # needle-downloads bucket first, then copy this into website\public and deploy the site.
    $site = 'https://needle.nnx.fyi'
    @{
        tag_name = "v$version"
        html_url = "$site/"
        draft = $false
        prerelease = $false
        assets = @(($artifacts + $sums) | ForEach-Object {
            $name = Split-Path $_ -Leaf
            @{ name = $name; browser_download_url = "$site/download/$name" }
        })
    } | ConvertTo-Json -Depth 4 | ForEach-Object {
        # Without a byte-order mark, which JSON readers (Needle's included) reject.
        [System.IO.File]::WriteAllText((Join-Path $workspace 'dist\latest.json'), $_, (New-Object System.Text.UTF8Encoding $false))
    }

    # winget manifests, ready to submit to microsoft/winget-pkgs once the release is published.
    if ($iscc) {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $setup).Hash
        $manifests = Join-Path $workspace "dist\winget\$version"
        New-Item -ItemType Directory -Path $manifests -Force | Out-Null
        $id = 'nnxdot.Needle'
        $url = "https://needle.nnx.fyi/download/Needle-Setup-$version.exe"
        @"
PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.6.0
"@ | Set-Content -LiteralPath (Join-Path $manifests "$id.yaml")
        @"
PackageIdentifier: $id
PackageVersion: $version
InstallerType: inno
Scope: user
InstallModes:
  - interactive
  - silent
UpgradeBehavior: install
FileExtensions: [flac, mp3, m4a, aac, ogg, opus, wav, aiff, aif, wv, ape, dsf, cue]
Installers:
  - Architecture: x64
    InstallerUrl: $url
    InstallerSha256: $hash
ManifestType: installer
ManifestVersion: 1.6.0
"@ | Set-Content -LiteralPath (Join-Path $manifests "$id.installer.yaml")
        @"
PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: NNX
PublisherUrl: https://nnx.fyi/
PublisherSupportUrl: https://needle.nnx.fyi/help
PrivacyUrl: https://needle.nnx.fyi/privacy
Author: NNX
PackageName: Needle
PackageUrl: https://needle.nnx.fyi/
License: Freeware
Copyright: Copyright (c) 2026 NNX
ShortDescription: A music player for the music you own.
Description: Needle plays the music files you own, with lossless playback, a parametric equalizer, karaoke lyrics, radio from your own library, sound effects from plugins, and every speaker in your home.
Moniker: needle
Tags: [music, player, flac, lyrics, equalizer, chromecast, dlna, airplay]
ManifestType: defaultLocale
ManifestVersion: 1.6.0
"@ | Set-Content -LiteralPath (Join-Path $manifests "$id.locale.en-US.yaml")
    }
    Write-Output "Built Needle $version in $(Join-Path $workspace 'dist')"
} finally { Pop-Location }
