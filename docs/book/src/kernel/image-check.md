<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The image check and the boot path

Before the first task runs, the shim core checks that the image table, the kernel image and each
task image are the bytes that the build wrote. At a difference, the shim core commands the safe
state (SPH-SHIM-058). This page explains what the check covers, how the build seals the images, and
what the boot path of the integrator does.

## What the check detects

The check detects a random fault: a flash cell that changed, or an update that did not write an
image completely. It compares the CRC-32C of each image with a value that the build wrote into the
image table.

The check does not detect a change by an attacker. An attacker who writes the flash also writes a
matching CRC. Code that an attacker can replace cannot check its own authenticity, so the
authenticity check belongs to the boot path, before the kernel runs (SPH-AC-049). The kernel thus
holds no cryptographic code.

| Threat | Detected by | Where |
| --- | --- | --- |
| A changed flash cell, an incomplete write | CRC-32C of each image | Shim core, at boot (SPH-SHIM-058) |
| An image that an attacker changed | A signature over the image | Boot path of the integrator (SPH-AC-049) |
| An older signed image | The security version | Boot path of the integrator (SPH-LIB-IMG-009) |

## CRC-32C

The CRC is CRC-32C (Castagnoli), with these parameters (SPH-BLD-049):

| Parameter | Value |
| --- | --- |
| Polynomial | 0x1EDC6F41 (reflected: 0x82F63B78) |
| Initial value | 0xFFFFFFFF |
| Input and output | Reflected |
| Final XOR | 0xFFFFFFFF |
| Check value of `123456789` | 0xE3069283 |

The choice depends on no chip. The polynomial of IEEE 802.3 keeps a Hamming distance of 4 only up to
91 607 bits, which is shorter than an image. CRC-32C keeps a Hamming distance of 4 up to
2 147 483 615 data bits, about 256 MiB, which is longer than an image in the flash of most
microcontrollers.
The check thus detects each error of 1, 2 or 3 bits in an image. The polynomial has the factor x+1,
so the check also detects each error of an odd number of bits. A chip with no CRC unit for this polynomial computes the
CRC in software, and its boot takes longer.

The table crate `hs-sophron-table` holds a table of 256 words, with one lookup for each byte. The
build tool and the shim core use it. A Kani harness proves that each lookup is eight steps of the
bitwise definition.

On the 32 tasks of the QEMU scenario system, about 174 KB of images, the check at boot takes about
2.1 million instructions on `mps2-an386`.

## What each CRC covers

The image table ends with an image part that holds the CRCs (SPH-BLD-049):

| Record | Fields | Bytes that the CRC covers |
| --- | --- | --- |
| Kernel image | start address, length, CRC-32C | The loadable content of the kernel executable, from its lowest load address to the start of the image table. |
| Task image, one for each task | length, CRC-32C | The loadable content of the task executable, from the base of its code region. |
| Table CRC | CRC-32C | Each byte of the image table before this field. |

The image table is the last flash content of the kernel image. The kernel image thus ends where the
table starts, and the CRC of the kernel image does not cover the CRCs that the table holds. The table
CRC covers them.

The shim core reads each image through the architecture layer, 64 bytes at a time. It commands the
safe state when one of these is true:

- a CRC differs from its value in the image table;
- the length of the kernel image or of a task image is zero;
- the length of a task image is larger than its code region;
- the kernel image ends past the end of the address space.

A zero length shows an image that the build did not seal. The check runs before the shim core uses
any other record of the table, and before it changes memory.

## Seal the images after the link

The CRCs depend on the linked images, so the build tool cannot write them into the generated source.
The build tool writes the image part as zero, and a step after the link fills it:

```sh
sophron-build seal <kernel-executable> <task-executable>...
```

The file name of a task executable is the name of its task. The step reads the loadable segments of
each executable at their physical addresses, computes each CRC, and writes the image part into the
table section of the kernel executable. A second seal of the same images writes the same bytes.

The step refuses to seal, and changes nothing, when one of these is true:

- the loadable content of an image has a gap;
- the kernel executable holds loadable content after its image table;
- a task image does not start at the base of its code region;
- a task of the table has no executable.

Flash in a gap holds no defined value, so a CRC over a gap cannot agree on the target. The kernel
linker script therefore ends each output section of flash on 16 bytes, and places the image table
last.

`scripts/seal-images.sh <directory> <kernel> <task>...` builds the tool and runs the step. Each
recipe that builds a kernel to run calls the script after `cargo build`. Seal the kernel of each
board, and of each core, with the task images of its core.

## The boot path of the integrator

Sophron supplies no bootloader. The integrator supplies the boot path that runs before the kernel,
and it checks the authenticity of each image (SPH-AC-049). The crate `hs-sophron-ota-format` gives
the image trailer, the signature check and the security version that a boot path can use. The page
[Update images](../libraries/update-images.md) describes it.

The boot path is not part of a safety function when the integrator meets these conditions:

| Condition | Requirement |
| --- | --- |
| The board holds each controlled output inactive from power-up, with no software. | SPH-AC-050 |
| The boot path drives no controlled output and no bus master. | SPH-AC-051 |
| The boot path takes no update decision on a reset that the running image did not request. | SPH-AC-052 |
| The boot time, with the image check of the kernel, is part of the recovery time of the system. | SPH-AC-053 |
| The integrator installs an image only on the board that it was built for. | SPH-AC-055 |

With these conditions, a defect of the boot path can stop the system, which is a safe state, and
cannot command an output. The kernel then checks the images for a random fault, which the boot path
does not need to do.

## Related pages

- [The start-up tests](start-up-tests.md)
- [The safe state and controlled pins](safe-state.md)
- [Update images](../libraries/update-images.md)
- [The manifest](../reference/manifest.md)
