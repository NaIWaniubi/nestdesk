# NestDesk Native Third-Party Notices

NestDesk Native is distributed under the MIT License; see `LICENSE`.
This file records third-party code and dependencies shipped with or used to build
the native executable.

## WIN MAC (adapted code)

- Project: WinMac
- Source: https://github.com/Maxodus126/WinMac
- Revision: `6cdee93e4ad1eb1f50560cfdc4c7c3dbead86e0a`
- Copyright: Copyright (c) 2026 Jayson Christopher Lim
- License: MIT
- License text: `THIRD_PARTY_LICENSES/WinMac-MIT.txt`
- Per-file attribution: `THIRD_PARTY_LICENSES/WINMAC-ATTRIBUTION.json`

Adapted areas include the native shell composition, window procedure/message
pump patterns, layered DIB presentation, GDI text rasterization, WGC backdrop
capture, glass rendering primitives, card layout/widgets, Dock Lite, unified
search, Control Center, and system-control adapters.

## Rust dependencies

Versions below are the resolved versions in `nestdesk-native/Cargo.lock` at the
time of this release.

| Crate | Version | License | Upstream |
|---|---:|---|---|
| `tiny-skia` | 0.12.0 | BSD-3-Clause | https://github.com/linebender/tiny-skia |
| `windows` | 0.58.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `windows-core` | 0.58.0 | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| `serde` | 1.0.229 | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_json` | 1.0.154 | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |

The `windows` crate is generated from Microsoft Windows metadata. Its license
permits use under either the MIT license or the Apache License, Version 2.0.
The `tiny-skia` license is BSD-3-Clause; its copyright and license text remain
with the upstream project. Dependency license texts are available from the
upstream repositories and the local Cargo registry cache.

## Scope note

No AGPL or GPL project is listed as a code source. References to external
projects in design documents are conceptual only and do not indicate copied
code.
