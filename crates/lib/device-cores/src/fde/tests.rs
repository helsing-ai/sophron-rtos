// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// A 64-byte XTS key with distinct data- and tweak-key halves.
const KEY: [u8; 64] = {
    let mut k = [0u8; 64];
    let mut i = 0;
    while i < 64 {
        k[i] = (i as u8).wrapping_mul(3).wrapping_add(1);
        i += 1;
    }
    k
};

fn sample_sector() -> [u8; 512] {
    let mut p = [0u8; 512];
    for (i, b) in p.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(7).wrapping_add(0x11);
    }
    p
}

/// AES-256-XTS round-trips a full 512-byte sector, actually enciphers it, and
/// yields different ciphertext for the same plaintext in different sectors — the
/// tweak that makes XTS suited to random-access storage (SPH-LIB-XTS-001).
/// @relation(SPH-LIB-XTS-001, scope=function, role=Verifies)
#[test]
fn xts_roundtrip_and_tweak() {
    let x = xts_aes256(&KEY);
    let plain = sample_sector();

    let mut s0 = plain;
    x.encrypt_sector(0, &mut s0);
    assert_ne!(s0, plain, "sector 0 was not enciphered");

    let mut s1 = plain;
    x.encrypt_sector(1, &mut s1);
    assert_ne!(
        s0, s1,
        "the per-sector tweak did not diverge the ciphertext"
    );

    let mut back = s0;
    x.decrypt_sector(0, &mut back);
    assert_eq!(back, plain, "round-trip failed");

    // Decrypting under the wrong sector tweak must not recover the plaintext.
    let mut wrong = s0;
    x.decrypt_sector(1, &mut wrong);
    assert_ne!(wrong, plain, "wrong tweak should not decrypt");
}

/// The no_std XTS core matches the vetted `xts-mode` reference for the same key,
/// sector index, and data — cross-checking the tweak schedule and GF doubling
/// against an independent implementation (SPH-LIB-XTS-001).
/// @relation(SPH-LIB-XTS-001, scope=function, role=Verifies)
#[test]
fn matches_reference_impl() {
    use aes::cipher::generic_array::GenericArray;
    use aes::cipher::KeyInit;
    use aes::Aes256;
    use xts_mode::{get_tweak_default, Xts128};

    let mine = xts_aes256(&KEY);
    let reference = Xts128::new(
        Aes256::new(GenericArray::from_slice(&KEY[..32])),
        Aes256::new(GenericArray::from_slice(&KEY[32..])),
    );

    for sector in [0u128, 1, 42, 0xDEAD_BEEF, u128::from(u32::MAX)] {
        let plain = sample_sector();
        let mut a = plain;
        mine.encrypt_sector(sector, &mut a);
        let mut b = plain;
        reference.encrypt_sector(&mut b, get_tweak_default(sector));
        assert_eq!(a, b, "ciphertext mismatch vs reference at sector {sector}");
    }
}

/// The key halves that the constructor copies are overwritten before it returns, and the copy that
/// it gives the backend is overwritten when the backend is dropped (SPH-LIB-XTS-003).
/// @relation(SPH-LIB-XTS-003, scope=function, role=Verifies)
#[test]
fn the_copies_of_the_key_are_overwritten() {
    let mut halves = [[0xA5u8; 32]; 2];
    let cipher = xts_aes256_wiping(&KEY, &mut halves);
    assert_eq!(halves, [[0u8; 32]; 2], "a copy of a key half stayed");
    let mut sector = sample_sector();
    cipher.encrypt_sector(1, &mut sector);
    assert_ne!(
        sector,
        sample_sector(),
        "the cipher still works after the wipe"
    );
}

/// The software backend wipes its key schedule on drop, through the `zeroize` feature of `aes`.
/// @relation(SPH-LIB-XTS-003, scope=function, role=Verifies)
#[test]
fn the_key_schedule_is_wiped_on_drop() {
    fn wipes_on_drop<T: zeroize::ZeroizeOnDrop>() {}
    wipes_on_drop::<aes::Aes256>();
}
