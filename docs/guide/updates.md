# Updates

Lumen updates itself from signed releases, never silently. A new version is found by a check, downloaded and verified in the background if you allow it, and installed only when you click **Install and relaunch**.

## Channels, modes and delay

Settings > About > Updates:

| Setting | Values | Default |
| --- | --- | --- |
| Release channel | **Stable** (final releases) or **Beta** (also pre-releases such as `0.3.0-beta.1`) | Stable |
| Automatic updates | **Off** (no request until you press Check now), **Notify** (check daily, show the sidebar pill), **Download** (also fetch and verify in the background) | Off |
| Adoption delay | Now, 1, 3, 7, 14 or 30 days: background checks offer a release only after it has been published this long. A manual check ignores the delay | Now |

Failed background checks back off 1, 2, 4 ... minutes up to 6 hours. A feed that is unreachable never makes Lumen retry every frame.

The sidebar shows a pill under the session list while an update is available, downloading, ready or needs attention. It opens the update dialog, which says how the release is vouched for and links to the release notes of that version. It has one main button for the furthest step that works on this install: **Download** (or **Try again**), **Cancel download**, then **Install and relaunch**; **Roll back** is there when a previous version is kept. Where Lumen cannot install the release at all (a development build, a package-managed install, an older system, no file for this platform, an unsigned release you have not accepted), there is no download button: the dialog says why, and the release notes page has the files.

## Where releases come from

By default Lumen reads the GitHub releases of `Neo1228/Lumen` (`https://api.github.com/repos/Neo1228/Lumen/releases`). To use another feed set `LUMEN_RELEASES_URL` or `releases_url` in `<data dir>/updates.json`. A feed is either the GitHub releases API shape or a Lumen manifest (`latest.json`, schema 1):

```json
{
  "schema": 1,
  "version": "0.2.0",
  "notes": "What changed",
  "notes_url": "https://updates.invalid/0.2.0",
  "published": "2026-12-20T09:00:00Z",
  "min_os": { "macos": "13.4" },
  "artifacts": [
    { "os": "macos", "arch": "aarch64", "name": "Lumen-0.2.0-macos-aarch64.app.tar.gz",
      "url": "https://updates.invalid/Lumen-0.2.0-macos-aarch64.app.tar.gz",
      "sha256": "<64 hex digits>", "size": 31457280 }
  ]
}
```

Artifact names carry the platform for GitHub releases: `Lumen-<version>-macos-<arch>.app.tar.gz` (macOS bundle; `Lumen-<version>-macos-universal.app.zip` is also accepted and installed the same way), `Lumen-<arch>-<version>.AppImage`, `Lumen-<arch>-<version>.tar.gz` (Linux), `Lumen-<version>-windows-<arch>.zip` (Windows). A `.dmg`, `.deb` or any other file is offered as a manual download from the release page, never installed by Lumen. `scripts/release_checksums.sh` creates the macOS updater payload when `MACOS_APP` is set and writes `SHA256SUMS` for a release directory (the release workflow creates `Lumen-<version>-macos-universal.app.tar.gz` directly and passes the tag version).

Feed and payload URLs must be `https://` (plain `http://` only for `localhost`). Redirects are followed by hand, at most five, and each hop must pass the same rule plus the shared outbound address policy.

## Verification

* With a signing key configured, the manifest (or the release's `SHA256SUMS`) must carry a valid detached Ed25519 signature (`latest.json.minisig`, `SHA256SUMS.minisig`) or the release is refused. The signed hashes then protect every payload.
* Without a key the hashes still come over HTTPS from the release source; the dialog labels this "Checksum only (this release is not signed)" in a warning colour and Lumen refuses to download or install it. Only `"allow_unsigned": true` in `updates.json` (a developer opt-in, off by default) lets such a release through, and only in a build that embeds no release key: official builds ignore it, so an unsigned emergency release is installed by hand.
* A release that publishes no checksum is listed but never downloaded.
* After the download the SHA-256 of the file must match, or the file is deleted. Archives are unpacked by a bounded reader that refuses absolute paths, `..` and links that leave the destination.

The trust key is the key built into the app when the build embeds one (it cannot be replaced from `updates.json`), else the minisign public key in Settings (`public_key` in `updates.json`, minisign `.pub` text, base64 or hex) for self-hosted feeds. Release engineers make keys and signatures with Lumen itself, in the minisign format that stock `minisign -V` verifies:

```sh
lumen update keygen --out ./keys
lumen update sign --key ./keys/lumen-update.key dist/SHA256SUMS
lumen update verify --pub ./keys/lumen-update.pub dist/SHA256SUMS
```

### Embedding a release signing key

1. Run `lumen update keygen --out ./keys` once. It writes `keys/lumen-update.key` (the 64-hex private seed, mode 0600) and `keys/lumen-update.pub` (the public key). Keep the private key out of the repository and never put it in logs.
2. Build releases with the contents of `keys/lumen-update.pub` in the `LUMEN_UPDATE_PUBKEY` environment variable (read by `option_env!` in `crates/lumen-platform/src/updater/mod.rs`), so every installed copy trusts that key without user configuration. The release workflow takes it from the `LUMEN_UPDATE_PUBKEY` repository variable and the private key from the `LUMEN_UPDATE_KEY` secret; a tag build fails without them unless `allow_unsigned` is set. A build without the variable embeds no key. When a key is embedded, `public_key` in `updates.json` is ignored.
3. Add the contents of `keys/lumen-update.key` as the repository secret `LUMEN_UPDATE_KEY`. The release workflow signs `SHA256SUMS` with the Linux build of `lumen` and publishes `SHA256SUMS.minisig` next to `SHA256SUMS` when the secret is set; without the secret it publishes an unsigned checksum file, which the app labels "checksum only" and refuses to install. Set `LUMEN_REQUIRE_SIGNED_RELEASE=1` for `scripts/release_checksums.sh` to fail instead of publishing it.
4. Verify a downloaded release with `lumen update verify --pub ./keys/lumen-update.pub SHA256SUMS`.

For a local release directory, `LUMEN_UPDATE_KEY=./keys/lumen-update.key scripts/release_checksums.sh dist` packs the macOS payload, writes `SHA256SUMS` and its `.minisig`.

### Provenance and SBOM

Each published release carries a build provenance attestation and one CycloneDX SBOM per platform (`lumen-<platform>.cdx.json`), also attested. With the GitHub CLI:

```sh
gh attestation verify <downloaded file> --repo Neo1228/Lumen
gh attestation verify <downloaded file> --repo Neo1228/Lumen --predicate-type https://cyclonedx.org/bom
```

This checks where a file was built. The updater does not use it; its trust root stays the signing key.

## Installing and rolling back

The download resumes after an interruption (`Range` requests) and keeps its `.part` file when cancelled. Install is refused while agents are running or another Lumen window is open for the same data directory. Then, per platform:

| Platform | Payload | What the helper replaces |
| --- | --- | --- |
| macOS | `.app.tar.gz` or `.app.zip` | The enclosing `Lumen.app` |
| Linux AppImage | `.AppImage` | The running AppImage (`$APPIMAGE`) |
| Linux other | `.tar.gz` | The `lumen` binary, unless a package manager owns it (`/usr/bin`) |
| Windows | `.zip` | `lumen.exe` (hidden PowerShell helper; the running file is released first; relaunch arguments are preserved) |

The helper (`<data dir>/updates/helper.sh` or `helper.ps1`, mode 0700) waits for Lumen to exit, moves the old version to `<data dir>/updates/backup/`, moves the new one in, restores the old one if the move fails, and starts the new version. Arguments are passed as argv, never interpolated into a shell command. On the next start Lumen reports whether the update took effect. **Roll back** in Settings > About swaps the retained version back the same way. A development build, a `.deb`/`.rpm` install or an OS older than the release's `min_os` shows a clear reason instead of installing.
