# NestDesk Native v1.0 Release Notes

## Verified build (2026-11-28)

- Binary: `nestdesk-native/target/release/nestdesk-native.exe`
- Size: **1,860,096 bytes**
- SHA-256: **003a35cb07a692c076acd2d6df73bf5f2934cbfa68b09bf3b2b97bcd8d46ab72**
- Portable archive: `release/v1.0-native.zip` (911,519 bytes, SHA-256 **451cb9a50a5f513b3bb6e173cf076f2d35e599cb9dadb6c4d443918ca3e2de1b**)
- Tests: **180 passed / 0 failed** (`cargo test --offline --all-targets`)
- Strict lint: `cargo clippy --offline --all-targets -- -D warnings` passed
- Scripts: forbidden APIs 0 findings; licenses OK; S5 CLI 18/18; measure script 7/7; taskbar visible
- Real-machine soak (60min, 60s warmup, 118 stable samples): first frame **630ms**, Private **67.7MB**, Working Set **86.6MB**, stable CPU **0.233% single-core**, stable thread peak **10**, handles **no monotonic growth**, `ok=true`

WGC live capture is implemented as an independent worker and remains available with
`NESTDESK_ENABLE_WGC=1`. It is **off by default** because this machine's WGC runtime
adds about 30 process threads and exceeds the 120MB Private Bytes budget. When enabled,
the app monitors its own thread count and automatically falls back to wallpaper frost
above 12 threads. The default wallpaper-frost path passes every release budget above.

## Automated gates

Run from the repository root in PowerShell:

```powershell
$env:CARGO_BUILD_JOBS = '2'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
cargo test --offline --all-targets --manifest-path nestdesk-native/Cargo.toml
cargo clippy --offline --all-targets --manifest-path nestdesk-native/Cargo.toml -- -D warnings
cargo build --offline --release --manifest-path nestdesk-native/Cargo.toml
powershell -NoProfile -ExecutionPolicy Bypass -File tools/check-forbidden-apis.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tools/check-licenses.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tools/test-s5-cli.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tools/test-measure-native.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tools/measure-native.ps1 `
  -Exe nestdesk-native/target/release/nestdesk-native.exe `
  -Seconds 3600 -WarmupSeconds 60 `
  -Out nestdesk-native/target/s5-2-soak.json
```

`measure-native.ps1` exits non-zero and writes `ok=false` when any release gate
fails: executable size, first frame, stable Private Bytes, stable Working Set,
stable single-core CPU, thread count, handle growth, or an unavailable stable
sample window.

## Release directory

Create `release/v1.0-native/` containing only:

```text
nestdesk-native.exe
LICENSE
NOTICE
THIRD-PARTY.md
THIRD_PARTY_LICENSES/
```

Record the executable digest after copying:

```powershell
Get-FileHash release/v1.0-native/nestdesk-native.exe -Algorithm SHA256
```

Do not invent or reuse a digest from another build. The digest must be recorded
from the exact binary that is shipped.

## Data and rollback

Shared data remains in `%APPDATA%\NestDesk`. Native-only files are
`native-settings.json`, `native-layout.json`, and `metrics.json`; v0.9 ignores
them. `layout.json` is read-only to v2 and is never rewritten.

To roll back to v0.9:

1. Exit NestDesk Native and confirm `nestdesk-native.exe` has stopped.
2. Start the configured legacy executable, or run:
   `nestdesk-native.exe --launch-legacy --legacy-exe <path-to-nestdesk-app.exe>`.
3. Confirm v0.9 can read `settings.json`, `journal.jsonl`, `history.jsonl`,
   `radar.json`, `todo.json`, `note.txt`, and the unchanged `layout.json`.
4. Native settings/layout remain on disk, so starting v2 again resumes the
   native configuration while continuing to use the same shared data.

## Bundle commands

```powershell
nestdesk-native.exe --export-bundle . --data-dir "$env:APPDATA\NestDesk"
nestdesk-native.exe --import-bundle .\nestdesk-export-YYYYMMDD-HHMMSS `
  --data-dir "$env:APPDATA\NestDesk"
```

Export creates `nestdesk-export-YYYYMMDD-HHMMSS` when given a parent directory.
Import validates the manifest and SHA256 values, backs up current data to
`backup-<timestamp>`, and rolls back if applying the bundle fails.
