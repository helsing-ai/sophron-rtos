/* SPDX-FileCopyrightText: 2026 Helsing GmbH */
/* SPDX-License-Identifier: Apache-2.0 */
/* The kernel region of the target check image. The task regions come from sophron.ld, which the
   build tool generates from the manifest. */
MEMORY
{
  FLASH : ORIGIN = 0x08100000, LENGTH = 0x00010000
  RAM   : ORIGIN = 0x20080000, LENGTH = 0x00010000
}
REGION_ALIAS("SOPHRON_TABLE_MEMORY", FLASH);

ENTRY(sophron_reset);

SECTIONS
{
  .text : { KEEP(*(.text.sophron_reset)) *(.text .text.*) } > FLASH
  .rodata : { *(.rodata .rodata.*) } > FLASH
  .data : { *(.data .data.*) } > RAM
  .bss (NOLOAD) : { *(.bss .bss.*) } > RAM
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) }
}

INCLUDE sophron.ld
