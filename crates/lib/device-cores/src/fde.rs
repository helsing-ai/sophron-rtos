// @relation(SPH-LIB-XTS-001, SPH-LIB-XTS-002, SPH-LIB-XTS-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! SD full-disk encryption cipher: AES-256-XTS over fixed-size sectors (SPH-LIB-XTS-001).
//!
//! XTS is the length-preserving block mode for random-access storage: each sector is
//! enciphered under a tweak derived from its index, so identical plaintext in
//! different sectors yields different ciphertext without storing a per-block IV. The
//! mode is composed here in software over a 256-bit block-cipher seam
//! ([`BlockCipher256`]) so the same XTS path runs over the no_std software AES on the
//! host (and a non-crypto MCU) and, on the STM32H753, over the CRYP hardware AES block
//! (SPH-LIB-XTS-001). The 512-bit key is an independent data key and tweak key; the
//! caller supplies it at mount time, and the device does not store it at rest.
//!

use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use hs_sophron_block_device::{Aligned, BlockDevice};

/// AES block size in bytes.
pub const BLOCK: usize = 16;

/// The 256-bit block-cipher primitive XTS is composed over. The software backend
/// below uses the `aes` crate; an on-target backend drives the STM32H753 CRYP block so the
/// XTS composition is identical on host and hardware (SPH-LIB-XTS-001).
pub trait BlockCipher256 {
    /// Encipher one block in place with the key of the cipher.
    fn encrypt_block(&self, block: &mut [u8; BLOCK]);
    /// Decipher one block in place with the key of the cipher.
    fn decrypt_block(&self, block: &mut [u8; BLOCK]);
}

/// Software AES-256 block backend (no_std, `aes` crate) — the host path and the
/// fallback on a non-crypto MCU variant.
pub struct SoftwareAes256(Aes256);

impl SoftwareAes256 {
    /// A backend that expands the 256-bit `key`.
    pub fn new(key: &[u8; 32]) -> Self {
        Self(Aes256::new(GenericArray::from_slice(key)))
    }
}

impl BlockCipher256 for SoftwareAes256 {
    fn encrypt_block(&self, block: &mut [u8; BLOCK]) {
        let mut b = GenericArray::clone_from_slice(block);
        self.0.encrypt_block(&mut b);
        block.copy_from_slice(&b);
    }
    fn decrypt_block(&self, block: &mut [u8; BLOCK]) {
        let mut b = GenericArray::clone_from_slice(block);
        self.0.decrypt_block(&mut b);
        block.copy_from_slice(&b);
    }
}

/// Multiply the XTS tweak by the primitive element α in GF(2^128) — the modular
/// doubling applied between blocks — in little-endian byte order with reduction
/// polynomial x^128 + x^7 + x^2 + x + 1 (constant 0x87).
fn gf_mul_alpha(t: &mut [u8; BLOCK]) {
    let mut carry = 0u8;
    for b in t.iter_mut() {
        let next = *b >> 7;
        *b = (*b << 1) | carry;
        carry = next;
    }
    if carry != 0 {
        t[0] ^= 0x87;
    }
}

/// AES-256-XTS over a block-cipher seam: a data cipher and an independent tweak
/// cipher (the two halves of the 512-bit XTS key).
pub struct Xts256<C: BlockCipher256> {
    data: C,
    tweak: C,
}

impl<C: BlockCipher256> Xts256<C> {
    /// An XTS cipher from the data cipher and the tweak cipher. The two must hold
    /// independent keys.
    pub fn new(data: C, tweak: C) -> Self {
        Self { data, tweak }
    }

    /// The initial tweak for a sector: its little-endian index enciphered with the
    /// tweak key.
    fn sector_tweak(&self, sector: u128) -> [u8; BLOCK] {
        let mut t = sector.to_le_bytes();
        self.tweak.encrypt_block(&mut t);
        t
    }

    /// Encrypt one sector in place. `buf.len()` must be a non-zero multiple of the
    /// block size — a 512-byte SD sector is 32 blocks, so no ciphertext stealing is
    /// needed.
    pub fn encrypt_sector(&self, sector: u128, buf: &mut [u8]) {
        debug_assert!(!buf.is_empty());
        debug_assert!(buf.len().is_multiple_of(BLOCK));
        let mut t = self.sector_tweak(sector);
        for chunk in buf.chunks_mut(BLOCK) {
            let mut block = [0u8; BLOCK];
            for (b, (&c, &tv)) in block.iter_mut().zip(chunk.iter().zip(t.iter())) {
                *b = c ^ tv;
            }
            self.data.encrypt_block(&mut block);
            for (c, (&b, &tv)) in chunk.iter_mut().zip(block.iter().zip(t.iter())) {
                *c = b ^ tv;
            }
            gf_mul_alpha(&mut t);
        }
    }

    /// Decrypt one sector in place — the inverse of [`Self::encrypt_sector`].
    pub fn decrypt_sector(&self, sector: u128, buf: &mut [u8]) {
        debug_assert!(!buf.is_empty());
        debug_assert!(buf.len().is_multiple_of(BLOCK));
        let mut t = self.sector_tweak(sector);
        for chunk in buf.chunks_mut(BLOCK) {
            let mut block = [0u8; BLOCK];
            for (b, (&c, &tv)) in block.iter_mut().zip(chunk.iter().zip(t.iter())) {
                *b = c ^ tv;
            }
            self.data.decrypt_block(&mut block);
            for (c, (&b, &tv)) in chunk.iter_mut().zip(block.iter().zip(t.iter())) {
                *c = b ^ tv;
            }
            gf_mul_alpha(&mut t);
        }
    }
}

/// Build an AES-256-XTS cipher from the 64-byte XTS key (32-byte data key followed by
/// the 32-byte tweak key), using the software AES backend.
///
/// The key halves that the constructor copies are overwritten before it returns, and the backend
/// overwrites its key schedule when it is dropped (SPH-LIB-XTS-003).
pub fn xts_aes256(key: &[u8; 64]) -> Xts256<SoftwareAes256> {
    let mut halves = [[0u8; 32]; 2];
    xts_aes256_wiping(key, &mut halves)
}

/// Builds the cipher through the copies in `halves`, and overwrites them with a write that the
/// compiler does not remove. The caller owns the copies, so that a test can see the overwrite.
fn xts_aes256_wiping(key: &[u8; 64], halves: &mut [[u8; 32]; 2]) -> Xts256<SoftwareAes256> {
    halves[0].copy_from_slice(&key[..32]);
    halves[1].copy_from_slice(&key[32..]);
    let cipher = Xts256::new(
        SoftwareAes256::new(&halves[0]),
        SoftwareAes256::new(&halves[1]),
    );
    zeroize::Zeroize::zeroize(halves);
    cipher
}

/// A block device that encrypts each block on write and decrypts it on read, with the block
/// address as the XTS sector number (SPH-LIB-XTS-002). The file system above it and the card below it
/// do not change: the wrapper has the interface of the device that it wraps.
pub struct EncryptedDevice<D, C: BlockCipher256> {
    inner: D,
    cipher: Xts256<C>,
}

impl<D, C: BlockCipher256> EncryptedDevice<D, C> {
    /// Wraps `inner`, so that each block goes through `cipher`.
    pub fn new(inner: D, cipher: Xts256<C>) -> Self {
        Self { inner, cipher }
    }

    /// Gives the wrapped device back.
    pub fn into_inner(self) -> D {
        self.inner
    }
}

impl<D, C, const SIZE: usize> BlockDevice<SIZE> for EncryptedDevice<D, C>
where
    D: BlockDevice<SIZE>,
    C: BlockCipher256,
{
    type Error = D::Error;
    type Align = D::Align;

    fn read(
        &mut self,
        block_address: u32,
        data: &mut [Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), Self::Error> {
        self.inner.read(block_address, data)?;
        let first = u128::from(block_address);
        for (index, block) in data.iter_mut().enumerate() {
            self.cipher
                .decrypt_sector(first + index as u128, &mut block[..]);
        }
        Ok(())
    }

    /// Encrypts each block in a copy, one block at a time, so that the caller's buffer keeps its
    /// plaintext and the wrapper needs no buffer of the size of the request.
    fn write(
        &mut self,
        block_address: u32,
        data: &[Aligned<Self::Align, [u8; SIZE]>],
    ) -> Result<(), Self::Error> {
        let mut address = block_address;
        for block in data {
            let mut cipher_block = [Aligned(**block)];
            self.cipher
                .encrypt_sector(u128::from(address), &mut cipher_block[0][..]);
            self.inner.write(address, &cipher_block)?;
            address = address.wrapping_add(1);
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, Self::Error> {
        self.inner.size()
    }
}

#[cfg(test)]
mod tests;
