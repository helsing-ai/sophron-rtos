// @relation(SPH-LIB-MSC-010, SPH-LIB-MSC-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The SCSI commands of the transparent command set that the class answers (SPH-LIB-MSC-010), and
//! the sense data of the last command that failed.

/// The operation codes.
pub const TEST_UNIT_READY: u8 = 0x00;
pub const REQUEST_SENSE: u8 = 0x03;
pub const INQUIRY: u8 = 0x12;
pub const MODE_SENSE_6: u8 = 0x1A;
pub const START_STOP_UNIT: u8 = 0x1B;
pub const PREVENT_ALLOW_MEDIUM_REMOVAL: u8 = 0x1E;
pub const READ_FORMAT_CAPACITIES: u8 = 0x23;
pub const READ_CAPACITY_10: u8 = 0x25;
pub const READ_10: u8 = 0x28;
pub const WRITE_10: u8 = 0x2A;
pub const VERIFY_10: u8 = 0x2F;

/// A sense key, with its additional sense code and qualifier (SPC-4, section 4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sense {
    pub key: u8,
    pub code: u8,
    pub qualifier: u8,
}

/// No sense data.
pub const NO_SENSE: Sense = Sense {
    key: 0x00,
    code: 0x00,
    qualifier: 0x00,
};
/// ILLEGAL REQUEST, INVALID COMMAND OPERATION CODE.
pub const INVALID_COMMAND: Sense = Sense {
    key: 0x05,
    code: 0x20,
    qualifier: 0x00,
};
/// ILLEGAL REQUEST, LOGICAL BLOCK ADDRESS OUT OF RANGE.
pub const OUT_OF_RANGE: Sense = Sense {
    key: 0x05,
    code: 0x21,
    qualifier: 0x00,
};
/// MEDIUM ERROR, UNRECOVERED READ ERROR.
pub const MEDIUM_ERROR: Sense = Sense {
    key: 0x03,
    code: 0x11,
    qualifier: 0x00,
};

/// The answer to INQUIRY: a direct-access block device that can be removed, SPC-3, with the vendor
/// and product identifiers.
pub fn inquiry(vendor: &[u8; 8], product: &[u8; 16]) -> [u8; 36] {
    let mut data = [0u8; 36];
    data[1] = 0x80;
    data[2] = 0x05;
    data[3] = 0x02;
    data[4] = 31;
    crate::copy_bytes(&mut data[8..16], vendor);
    crate::copy_bytes(&mut data[16..32], product);
    crate::copy_bytes(&mut data[32..36], b"0001");
    data
}

/// The answer to READ CAPACITY (10): the last block address and the block length.
pub fn read_capacity(blocks: u32) -> [u8; 8] {
    let mut data = [0u8; 8];
    crate::copy_bytes(&mut data[0..4], &blocks.saturating_sub(1).to_be_bytes());
    crate::copy_bytes(&mut data[4..8], &(crate::BLOCK as u32).to_be_bytes());
    data
}

/// The answer to READ FORMAT CAPACITIES: one formatted capacity descriptor.
pub fn read_format_capacities(blocks: u32) -> [u8; 12] {
    let mut data = [0u8; 12];
    data[3] = 8;
    crate::copy_bytes(&mut data[4..8], &blocks.to_be_bytes());
    data[8] = 0x02;
    crate::copy_bytes(&mut data[9..12], &(crate::BLOCK as u32).to_be_bytes()[1..4]);
    data
}

/// The answer to MODE SENSE (6): a header with no block descriptor and no page, not write protected.
pub fn mode_sense() -> [u8; 4] {
    [3, 0, 0, 0]
}

/// The fixed sense data of REQUEST SENSE (SPC-4, section 4.5.3).
pub fn request_sense(sense: Sense) -> [u8; 18] {
    let mut data = [0u8; 18];
    data[0] = 0x70;
    data[2] = sense.key;
    data[7] = 10;
    data[12] = sense.code;
    data[13] = sense.qualifier;
    data
}

/// The block address and the count of blocks of a READ (10), WRITE (10) or VERIFY (10).
pub fn block_range(command: &[u8]) -> (u32, u32) {
    let mut address = [0u8; 4];
    let mut count = [0u8; 2];
    if let (Some(a), Some(c)) = (command.get(2..6), command.get(7..9)) {
        crate::copy_bytes(&mut address, a);
        crate::copy_bytes(&mut count, c);
    }
    (
        u32::from_be_bytes(address),
        u32::from(u16::from_be_bytes(count)),
    )
}

/// Tells whether `count` blocks from `address` are all inside a medium of `blocks` blocks
/// (SPH-LIB-MSC-011).
pub fn inside(address: u32, count: u32, blocks: u32) -> bool {
    let end = u64::from(address) + u64::from(count);
    end <= u64::from(blocks)
}
