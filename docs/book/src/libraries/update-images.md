<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Update images

This page describes `hs-sophron-ota-format`, the crate of the firmware image format. The library
name of the crate is `ota_format`.

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | `std`: the standard library. `sign`: the host-side image signing, which needs an allocator. It enables `std`. No feature is in the default build. |
| Requirements | `SPH-LIB-IMG` (`docs/requirements/libraries/80-image.sdoc`) |

The verification is always available and is `no_std`. It does not allocate. The tests run with the
`sign` feature.

The crate defines three records:

| Record | Position | Function |
| --- | --- | --- |
| The image trailer | The last `TRAILER_LEN` bytes of the image. | The integrity and the authenticity of the image. |
| The update manifest | A flash region of its own. | The length of a staged image, for the bootloader. |
| The image metadata record | `META_OFFSET` (0x400) from the start of the image. | The identity of the image. |

## The image trailer

A signed image is the payload followed by a trailer of `TRAILER_LEN` bytes (SPH-LIB-IMG-001):

```text
payload[0..img_len]
trailer: magic[8] | img_len[u32 LE] | reserved[u32] | sha256[32] | signature[64]
```

| Field | Content |
| --- | --- |
| `magic` | `MAGIC`, the bytes `SPHOTA01`. |
| `img_len` | The length of the payload, without the trailer. |
| `reserved` | Zero. |
| `sha256` | The SHA-256 of the payload. |
| `signature` | The ed25519 signature over the signed header: `magic`, `img_len`, `reserved` and `sha256`. |

The signed header has `SIGNED_HEADER_LEN` bytes, and the signature has `SIGNATURE_LEN` bytes. The
signature binds the payload through its hash.

## Verification

`verify_image(total_len, read, pubkey)` verifies a signed image of `total_len` bytes. The function
`read(offset, buf)` fills `buf` from `offset` of the image. The function hashes the payload in
bounded pieces, so it holds no copy of the image. It gives a `Meta` with `img_len`, or a
`VerifyError`:

| Error | Cause | Requirement |
| --- | --- | --- |
| `ShortImage` | The image is shorter than a trailer. | SPH-LIB-IMG-001 |
| `Read` | The reader did not supply the bytes. | SPH-LIB-IMG-002 |
| `BadMagic` | The trailer magic does not match. | SPH-LIB-IMG-001 |
| `LengthMismatch` | `img_len` does not agree with the image size. | SPH-LIB-IMG-001 |
| `HashMismatch` | The hash of the payload differs from the trailer. | SPH-LIB-IMG-002 |
| `BadSignature` | The signature does not verify against the public key, or the verification is not strict. | SPH-LIB-IMG-003, SPH-LIB-IMG-012 |

The signature verification is strict (SPH-LIB-IMG-012). It refuses a signature whose scalar S is
not less than the group order. It also refuses a signature or a public key that holds a point of
small order. Without these refusals, one signature can verify for more than one image.

`verify_slice(image, pubkey)` verifies an image that is in one slice.

With the `sign` feature, `sign_image(payload, signing_key)` gives the payload with its trailer.

## The update manifest

The trailer is at the end of the image, so a verifier needs the total length of the image. The
application writes the length after it stages an image, as an update manifest:

- `encode_manifest(total_len)` gives `MANIFEST_WRITE_LEN` bytes: `MANIFEST_MAGIC` (`SPHUPD01`), the
  total length as a little-endian `u32`, and zero padding to one 256-bit flash word.
- `decode_manifest(bytes)` gives the total length, or `None` when the magic does not match.

`candidate_is_valid(read_manifest, read_image, pubkey)` decodes the manifest and verifies the image
that it describes. A read that fails gives `false`.

`verify_image` is the means of the authenticity check that SPH-AC-049 requires of the boot path of
the integrator. The boot path calls it before the kernel runs.

## The image metadata record: module `meta`

The image metadata record holds the identity of an image (SPH-LIB-IMG-004). A bootloader, an update
receiver and a bench tool read it and do not run the image. The record has a fixed layout of
little-endian integers and fixed-size fields (SPH-LIB-IMG-006):

```text
magic[4] "SPHM" | format[u16] | reserved[u16] | name[32] | board[32] | version[32]
| revision[40] | manifest_sha256[32] | security_version[u32]
```

| Field | Size constant | Content |
| --- | --- | --- |
| `magic` | none | `META_MAGIC`, the bytes `SPHM`. |
| `format` | none | The format version of the record, `META_FORMAT`. |
| `name` | `NAME_LEN` | The image name. |
| `board` | `BOARD_LEN` | The board. |
| `version` | `VERSION_LEN` | The image version. |
| `revision` | `REVISION_LEN` | The source revision, as a git commit. |
| `manifest_sha256` | `HASH_LEN` | The SHA-256 of the system manifest. |
| `security_version` | `SECURITY_VERSION_LEN` | The security version, a little-endian `u32` (SPH-LIB-IMG-010). |

A text field holds UTF-8 bytes followed by zero bytes. A full field has no zero byte. The record has
`META_LEN` bytes.

The image version is text, which a reader cannot compare with a minimum. The security version is a
number, so that a rollback check can refuse an image older than a minimum (SPH-LIB-IMG-009). The
record is in the signed payload, so the signature covers the security version.

The record is at `META_OFFSET`, 0x400 bytes from the start of the image (SPH-LIB-IMG-007). A reader
finds it with no search. The record is in the payload, so the trailer signature covers it
(SPH-LIB-IMG-005). A change to a field makes the signature check fail.

The module has these functions:

- `encode_meta(&meta)` gives the bytes of an `ImageMeta`, or `MetaError::FieldTooLong`.
- `decode_meta(bytes)` gives an `ImageMeta`.
- `image_meta(image)` reads the record at `META_OFFSET` of an image.
- `check_security_version(&meta, minimum)` refuses a record whose security version is lower than
  `minimum` (SPH-LIB-IMG-009). It gives `AdmitError::SecurityVersionTooLow`.
- `check_board(&meta, board)` refuses a record whose `board` field is not exactly `board`
  (SPH-AC-055). It gives `AdmitError::WrongBoard`. The integrator calls it in the installation
  process and in the boot path.

Call both checks on the record of an image that `verify_image` accepted, so that the signature
covers the fields that the checks read.

`decode_meta` refuses a record and reads no default value in its place (SPH-LIB-IMG-008). The
refusals are these `MetaError` values:

| Error | Cause |
| --- | --- |
| `Short` | The bytes are shorter than a record. |
| `BadMagic` | The magic does not match. |
| `UnsupportedFormat(format)` | The crate does not read the format version. |
| `BadField` | A text field is not UTF-8, or holds a byte that is not zero after its first zero byte. |

## Users

The build tool writes the image metadata record into each kernel image, in the section
`.sophron.meta` at offset 0x400 of the flash (SPH-BLD-009). The fields come from the `[image]` table
of the manifest, with the security version, the board of the kernel image and the SHA-256 of the
manifest text. A task image has no record, so one task image runs on each board of a family.

The build tool has its own code for the record, and does not depend on this crate. No demonstration
system calls the trailer verification. The tests of the crate are in
`crates/lib/ota-format/src/tests.rs`.

This example verifies a signed image in memory and reads its identity:

```rust,ignore
use ota_format::meta::image_meta;
use ota_format::{VerifyError, verify_slice};

fn identify(image: &[u8], pubkey: &[u8; 32]) -> Result<(), VerifyError> {
    let meta = verify_slice(image, pubkey)?;
    let payload = &image[..meta.img_len as usize];
    if let Ok(identity) = image_meta(payload) {
        // identity.name, identity.board, identity.version, identity.revision,
        // identity.security_version
    }
    Ok(())
}
```

## Related pages

- [Libraries overview](overview.md)
- [The manifest](../reference/manifest.md)
- [The image check and the boot path](../kernel/image-check.md)
