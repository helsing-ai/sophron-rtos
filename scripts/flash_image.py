# @relation(DEMO-S32K3-002, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Writes one flash image from a kernel image and its task images.

Each loadable segment goes at its physical address. The script fails when the kernel image does not
start at the base of the flash memory, or when a segment is outside the flash memory or overlaps
another segment. The output is a binary from the base, or Motorola S-records when the name ends in
`.srec`, which a debugger loads in one step.

Usage: flash_image.py <base> <size> <output> <kernel-elf> [<task-elf>...]
"""

import struct
import sys

PT_LOAD = 1


def load_segments(path):
    """Gives (physical address, bytes) for each loadable segment with bytes in the file."""
    data = open(path, "rb").read()
    if data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1:
        raise SystemExit(f"{path}: not a 32-bit little-endian ELF file")
    phoff, = struct.unpack_from("<I", data, 0x1C)
    phentsize, phnum = struct.unpack_from("<HH", data, 0x2A)
    segments = []
    for index in range(phnum):
        kind, offset, _vaddr, paddr, filesz = struct.unpack_from(
            "<IIIII", data, phoff + index * phentsize
        )
        if kind == PT_LOAD and filesz > 0:
            segments.append((paddr, data[offset : offset + filesz]))
    return segments


def build_image(base, size, kernel, tasks):
    """Gives the flash image of the kernel and the tasks, without the erased bytes at its end."""
    kernel_segments = load_segments(kernel)
    if min(address for address, _ in kernel_segments) != base:
        raise SystemExit(f"{kernel}: the kernel image does not start at 0x{base:08x}")
    image = bytearray(b"\xff" * size)
    used = []
    for path in [kernel, *tasks]:
        for address, content in load_segments(path):
            end = address + len(content)
            if address < base or end > base + size:
                raise SystemExit(f"{path}: segment at 0x{address:08x} is outside the flash memory")
            for start, stop, owner in used:
                if address < stop and start < end:
                    raise SystemExit(f"{path}: segment at 0x{address:08x} overlaps {owner}")
            used.append((address, end, path))
            image[address - base : end - base] = content
    return bytes(image.rstrip(b"\xff"))


def srecords(base, image, width=32):
    """Gives the image as S3 records of `width` bytes, with an S7 record that starts at the base."""
    lines = []
    for offset in range(0, len(image), width):
        chunk = image[offset : offset + width]
        if chunk == b"\xff" * len(chunk):
            continue
        body = struct.pack(">BI", len(chunk) + 5, base + offset) + chunk
        lines.append(f"S3{body.hex().upper()}{(~sum(body)) & 0xFF:02X}")
    end = struct.pack(">BI", 5, base)
    lines.append(f"S7{end.hex().upper()}{(~sum(end)) & 0xFF:02X}")
    return "\n".join(lines) + "\n"


def main(arguments):
    if len(arguments) < 4:
        raise SystemExit(__doc__)
    base, size, output, kernel, *tasks = arguments
    base, size = int(base, 0), int(size, 0)
    image = build_image(base, size, kernel, tasks)
    if output.endswith(".srec"):
        open(output, "w").write(srecords(base, image))
    else:
        open(output, "wb").write(image)
    print(f"{output}: {len(image)} bytes from 0x{base:08x}")


if __name__ == "__main__":
    main(sys.argv[1:])
