<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Licensing

Sophron is open source. The copyright holder is Helsing GmbH.

## The licence of each file

Each file states its licence and its copyright holder in an SPDX header, as the REUSE Specification
3.3 defines (SPH-PROC-056). For a file that cannot hold a header, for example a lock file or a
requirements document, `REUSE.toml` at the repository root states them. The directory `LICENSES/`
holds the text of each licence.

Each public file of Sophron is licensed under the Apache License 2.0 (`Apache-2.0`), with the
copyright holder Helsing GmbH (SPH-PROC-057). This covers source code, build files, scripts,
configuration, proof models, data files, documentation, requirements, the architecture model and
the dated records.

The workspace `Cargo.toml` gives the licence `Apache-2.0`, and each Sophron crate takes it with
`license.workspace = true` or states it in its own `Cargo.toml` (SPH-PROC-057). Each crate also
states `publish = false` or takes it from the workspace, so that a `cargo publish` of the
repository uploads nothing.

Apache-2.0 is a permissive licence with an explicit patent grant. Code and documentation share one
licence, so a user can combine Sophron code, code samples, requirements and documentation with
material under another licence.

The recipe `just licences` runs `reuse lint`, which refuses a public file with no licence or no
copyright holder. `just check` runs it. `scripts/apply_spdx.py` writes the header of each new
source file.

## Third-party code in the repository

The repository holds third-party code in these crates. Each crate keeps its own licence and the
copyright notice of its origin in its `LICENSE` file, and `REUSE.toml` states both for each file of
the crate.

| Crate | Origin | Licence | Changes |
| --- | --- | --- | --- |
| `crates/lib/usb-device` | `usb-device` 0.3.2, rust-embedded-community | MIT, copyright 2018 Matti Virkkunen | No `defmt` or `log` feature, no test class, and each panic path changed to an error or a bounded value. |
| `crates/lib/usbd-serial` | `usbd-serial` 0.2.2, mvirkkunen | MIT, copyright 2019 Matti Virkkunen | The `embedded-hal` 0.2 serial traits removed, `embedded-io` of the workspace version, and each `unsafe` site changed to a safe form. |
| `crates/lib/exfat` | `ninjasource/exfat-slim` by David Haig, at commit `2ffd2c2` | Apache-2.0 | Substantially rewritten, with its own validation, proofs and fuzz target. The Sophron copy is blocking. Each derived source file states that Helsing changed it, and `NOTICE` gives the origin. |
| `crates/lib/storage/src/upcase.bin` | The recommended up-case table of the exFAT specification, section 7.2.5.1, Microsoft | `CC-BY-4.0`, copyright 2019 Microsoft Corporation | None. |

The `Cargo.toml` of each crate lists the changes in a comment. The `README.md` and `HISTORY.md`
files of `crates/lib/exfat` give the defects that Helsing corrected when it rewrote the crate.

The MIT licence permits use, change and distribution. It requires that each copy holds the copyright
notice and the licence text. The Apache-2.0 licence also requires a notice in each changed file
that states the change, and a copy of the licence with each distribution.

## Dependencies

`Cargo.lock` pins each dependency that Cargo downloads. The recipe `just supply-chain` runs
`cargo deny`, which refuses a dependency with a licence that `deny.toml` does not permit. These
licences are permitted:

- Apache-2.0.
- MIT.
- Unicode-3.0.
- BSD-3-Clause. It arrives through `ed25519-dalek`, `curve25519-dalek` and `subtle`, which verify
  the signature of an update image. The `zstd-sys` crate states MIT or Apache-2.0, and bundles the
  zstd library under BSD-3-Clause. The `mcap` crate reaches it in the tests of the recorder and the
  host port.
- 0BSD. It arrives through `smoltcp` and `managed`, in the network task.

Run `cargo deny check licenses` to see the licence of each dependency.

No third-party crate goes into a Safety crate. The Safety crates use only the Rust `core` library.
The repository test of `hs-ha-lint` lists the pre-existing software elements that a Safety crate
may use, and refuses each other dependency of a Safety crate.
