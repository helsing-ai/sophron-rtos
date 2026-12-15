// @relation(SPH-TGT-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the address arithmetic of a DMA buffer handle (HA-PANIC-EVIDENCE).

use super::DmaBuffer;

fn any_buffer() -> DmaBuffer {
    DmaBuffer::from_start_code(kani::any(), kani::any(), kani::any())
}

/// For every buffer and offset: `word_address` does not panic, and gives an address exactly when
/// the word lies in the buffer, the offset is a multiple of 4, and the address does not wrap. The
/// address is the base plus the offset (SPH-TGT-012).
/// @relation(SPH-TGT-012, scope=function, role=Verifies)
#[kani::proof]
fn word_address_is_an_aligned_word_inside_the_buffer() {
    let buffer = any_buffer();
    let offset: usize = kani::any();
    let inside = offset.checked_add(4).is_some_and(|end| end <= buffer.size);
    let aligned = offset % 4 == 0;
    let address = buffer.base.checked_add(offset);
    match buffer.word_address(offset) {
        Some(found) => {
            assert!(inside && aligned);
            assert_eq!(Some(found), address);
        }
        None => assert!(!(inside && aligned && address.is_some())),
    }
}

/// For every buffer and offset: `split_at` does not panic. It divides the buffer exactly when the
/// offset is a multiple of 4 and not above the length. The two parts keep the index, touch, and
/// together hold the bytes of the buffer; otherwise the buffer comes back unchanged (SPH-TGT-012).
/// @relation(SPH-TGT-012, scope=function, role=Verifies)
#[kani::proof]
fn split_gives_two_adjacent_parts_of_the_buffer() {
    let buffer = any_buffer();
    let (base, size, index) = (buffer.base, buffer.size, buffer.index);
    let offset: usize = kani::any();
    let permitted = offset % 4 == 0 && offset <= size;
    match buffer.split_at(offset) {
        Ok((first, second)) => {
            assert!(permitted);
            assert_eq!((first.base, first.size, first.index), (base, offset, index));
            assert_eq!(second.base, base + offset);
            assert_eq!(second.size, size - offset);
            assert_eq!(second.index, index);
        }
        Err(back) => {
            assert!(!permitted);
            assert_eq!((back.base, back.size, back.index), (base, size, index));
        }
    }
}
