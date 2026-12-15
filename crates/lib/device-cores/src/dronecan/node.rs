// @relation(SPH-LIB-DEV-086, SPH-LIB-DEV-087, SPH-LIB-DEV-088, SPH-LIB-DEV-089, SPH-LIB-DEV-090, SPH-LIB-DEV-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The node side of DroneCAN (UAVCAN v0): the broadcasts that a node sends, the service requests
//! that it serves and its service responses.
//!
//! This module is the mirror of the client side in [`super`] and [`super::messages`]. It encodes
//! the node status with its vendor code and the air data, magnetic field and range broadcasts,
//! decodes the parameter, restart and firmware update requests, and encodes the responses to them
//! and to the node information request. Each layout is the classic CAN layout with the tail array
//! optimisation: the last dynamic array of a transfer carries no length prefix.
//!
//! Each field of each type here is byte-aligned, except the bit fields that the client side already
//! packs: the node status byte, the parameter index with the union tag, and the range sensor type
//! with the reading type. The module reuses those packers and the identifier, framing and CRC code
//! of [`super`].

use super::messages::scalar_at;
use super::{
    encode_node_status, read_value, transfer_crc, value_tag, write_value_payload, NodeHealth,
    NodeMode, ParamValue, Reassembler, ServiceId,
};

/// `uavcan.protocol.GetNodeInfo` service data-type id.
pub const GET_NODE_INFO_ID: u8 = 1;
/// `uavcan.protocol.GetNodeInfo` signature; it seeds the transfer CRC.
pub const GET_NODE_INFO_SIGNATURE: u64 = 0xEE46_8A81_21C4_6A9E;
/// `uavcan.protocol.RestartNode` service data-type id.
pub const RESTART_NODE_ID: u8 = 5;
/// `uavcan.protocol.RestartNode` signature; it seeds the transfer CRC.
pub const RESTART_NODE_SIGNATURE: u64 = 0x569E_0539_4A30_17F0;
/// `uavcan.protocol.RestartNode.MAGIC_NUMBER`.
pub const RESTART_MAGIC: u64 = 0xAC_CE55_1B1E;
/// `uavcan.protocol.file.BeginFirmwareUpdate` service data-type id.
pub const BEGIN_FIRMWARE_UPDATE_ID: u8 = 40;
/// `uavcan.protocol.file.BeginFirmwareUpdate` signature; it seeds the transfer CRC.
pub const BEGIN_FIRMWARE_UPDATE_SIGNATURE: u64 = 0xB7D7_25DF_7272_4126;
/// `uavcan.protocol.file.BeginFirmwareUpdate.ERROR_OK`.
pub const FIRMWARE_UPDATE_OK: u8 = 0;

/// The flag of `optional_field_flags` that marks `vcs_commit` as valid.
pub const SOFTWARE_VCS_COMMIT: u8 = 1;
/// The flag of `optional_field_flags` that marks `image_crc` as valid.
pub const SOFTWARE_IMAGE_CRC: u8 = 2;

/// The longest node name of `uavcan.protocol.GetNodeInfo`.
pub const MAX_NODE_NAME: usize = 80;
/// The longest parameter name of `uavcan.protocol.param.GetSet`.
pub const MAX_PARAM_NAME: usize = 92;
/// The longest string value of `uavcan.protocol.param.Value`.
pub const MAX_STRING_VALUE: usize = 128;
/// The longest file path of `uavcan.protocol.file.Path`.
pub const MAX_PATH: usize = 200;
/// The longest error message of a `uavcan.protocol.file.BeginFirmwareUpdate` response.
pub const MAX_ERROR_MESSAGE: usize = 127;

/// The bytes of a GetNodeInfo response before the node name.
const NODE_INFO_FIXED: usize = 41;
/// The largest GetNodeInfo response: the fixed fields and the longest name.
pub const NODE_INFO_RESPONSE_MAX: usize = NODE_INFO_FIXED + MAX_NODE_NAME;
/// The largest `Value`: the tag byte, the length prefix and the longest string.
const VALUE_MAX: usize = 1 + 1 + MAX_STRING_VALUE;
/// The largest `NumericValue`: the tag byte and an integer.
const NUMERIC_VALUE_MAX: usize = 1 + 8;
/// The largest GetSet response: a string value and a string default of the longest length, two
/// integer bounds and the longest name.
pub const GETSET_RESPONSE_MAX: usize = 2 * VALUE_MAX + 2 * NUMERIC_VALUE_MAX + MAX_PARAM_NAME;
/// The largest BeginFirmwareUpdate response: the error code and the longest message.
pub const BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX: usize = 1 + MAX_ERROR_MESSAGE;
/// The largest payload that an encoder of this module gives, the largest of the maxima above. A
/// caller sizes one buffer for each response with it.
pub const MAX_NODE_PAYLOAD: usize = max(
    NODE_INFO_RESPONSE_MAX,
    max(GETSET_RESPONSE_MAX, BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX),
);

/// The largest GetSet request: the index byte, the tag byte with the high index bits, the length
/// prefix and the longest string, and the longest name.
pub const GETSET_REQUEST_MAX: usize = 2 + 1 + MAX_STRING_VALUE + MAX_PARAM_NAME;
/// The largest BeginFirmwareUpdate request: the source node and the longest path.
pub const BEGIN_FIRMWARE_UPDATE_REQUEST_MAX: usize = 1 + MAX_PATH;
/// The largest request that a node serves. [`NodeReceiver`] reassembles a request up to this
/// length.
pub const NODE_REQUEST_MAX: usize = max(GETSET_REQUEST_MAX, BEGIN_FIRMWARE_UPDATE_REQUEST_MAX);
/// The requests that a [`NodeReceiver`] reassembles at the same time. Each slot holds
/// [`NODE_REQUEST_MAX`] bytes, so the receiver holds about 1 KiB of RAM, less than the eight slots
/// of 128 bytes of [`Reassembler::new`]. A node serves a few clients, and a single-frame request
/// takes no slot.
pub const NODE_REQUEST_SLOTS: usize = 4;

/// The larger of two sizes, for a constant.
const fn max(a: usize, b: usize) -> usize {
    if a > b {
        a
    } else {
        b
    }
}

/// The transfer IDs have 5 bits.
const TRANSFER_ID_MASK: u8 = 0x1F;

/// A byte-aligned payload under construction. Each write that does not fit gives `None`, so an
/// encoder gives a whole payload or none.
struct Cursor<'a> {
    out: &'a mut [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(out: &'a mut [u8]) -> Self {
        Self { out, at: 0 }
    }

    fn put(&mut self, bytes: &[u8]) -> Option<()> {
        self.out
            .get_mut(self.at..self.at + bytes.len())?
            .copy_from_slice(bytes);
        self.at += bytes.len();
        Some(())
    }

    fn byte(&mut self, value: u8) -> Option<()> {
        self.put(&[value])
    }

    /// A `Value` union: the `void5` and the 3-bit tag in one byte, then its payload.
    fn value(&mut self, value: ParamValue<'_>) -> Option<()> {
        if let ParamValue::Str(s) = value {
            if s.len() > MAX_STRING_VALUE {
                return None;
            }
        }
        self.byte(value_tag(&value))?;
        self.at = write_value_payload(self.out, self.at, value)?;
        Some(())
    }

    fn finish(self) -> usize {
        self.at
    }
}

// --- Broadcasts (SPH-LIB-DEV-086) ---

/// `uavcan.protocol.NodeStatus` as a node broadcasts it.
///
/// @relation(SPH-LIB-DEV-086, scope=function)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeStatus {
    /// The time since the start of the node, in seconds.
    pub uptime_sec: u32,
    /// The health of the node.
    pub health: NodeHealth,
    /// The mode of the node.
    pub mode: NodeMode,
    /// A value that the vendor of the node defines.
    pub vendor_specific_status_code: u16,
}

impl NodeStatus {
    /// Encode the node status (7 bytes, single-frame). The first five bytes come from
    /// [`encode_node_status`]; the vendor code follows, little-endian.
    ///
    /// @relation(SPH-LIB-DEV-086, scope=function)
    pub fn encode(&self) -> [u8; 7] {
        let mut p = encode_node_status(self.uptime_sec, self.health, self.mode);
        p[5..7].copy_from_slice(&self.vendor_specific_status_code.to_le_bytes());
        p
    }
}

pub use super::broadcast::{
    encode_magnetic_field, encode_range, encode_raw_air_data, MAGNETIC_FIELD_LEN, RANGE_LEN,
    RAW_AIR_DATA_LEN,
};

// --- Requests (SPH-LIB-DEV-087) ---

/// A decoded `uavcan.protocol.param.GetSet` request.
///
/// @relation(SPH-LIB-DEV-087, scope=function)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GetSetRequest<'a> {
    /// The index of the parameter; the node uses it only when the name is empty.
    pub index: u16,
    /// The value to set, or [`ParamValue::Empty`] to read.
    pub value: ParamValue<'a>,
    /// The name of the parameter; empty to read by index.
    pub name: &'a [u8],
}

/// Decode a GetSet request. Byte 0 holds the low 8 bits of the `uint13` index, byte 1 its high 5
/// bits in `[7:3]` and the `Value` union tag in `[2:0]`; the value payload and the name follow,
/// byte-aligned. Gives `None` for a payload that ends early, an undefined union tag, or a string
/// value or a name longer than its DSDL bound.
///
/// @relation(SPH-LIB-DEV-087, scope=function)
pub fn decode_getset_request(p: &[u8]) -> Option<GetSetRequest<'_>> {
    let low = *p.first()?;
    let high = *p.get(1)?;
    let index = u16::from(low) | (u16::from(high >> 3) << 8);
    // `read_value` takes the tag from the low three bits of the byte it starts at.
    let mut i = 1usize;
    let value = read_value(p, &mut i)?;
    if let ParamValue::Str(s) = value {
        if s.len() > MAX_STRING_VALUE {
            return None;
        }
    }
    let name = p.get(i..)?;
    if name.len() > MAX_PARAM_NAME {
        return None;
    }
    Some(GetSetRequest { index, value, name })
}

/// Decode the magic number of a RestartNode request (`uint40`). The caller decides whether a
/// wrong magic number refuses the restart.
///
/// @relation(SPH-LIB-DEV-087, scope=function)
pub fn decode_restart_request(p: &[u8]) -> Option<u64> {
    scalar_at(p, 0, 40)
}

/// A decoded `uavcan.protocol.file.BeginFirmwareUpdate` request.
///
/// @relation(SPH-LIB-DEV-087, scope=function)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeginFirmwareUpdate<'a> {
    /// The node that serves the image, or 0 for the sender of the request.
    pub source_node_id: u8,
    /// The path of the image file on that node.
    pub path: &'a [u8],
}

/// Decode a BeginFirmwareUpdate request: the source node, then the path as the tail array.
/// Gives `None` for an empty payload or a path longer than its DSDL bound.
///
/// @relation(SPH-LIB-DEV-087, scope=function)
pub fn decode_begin_firmware_update(p: &[u8]) -> Option<BeginFirmwareUpdate<'_>> {
    let (&source_node_id, path) = p.split_first()?;
    if path.len() > MAX_PATH {
        return None;
    }
    Some(BeginFirmwareUpdate {
        source_node_id,
        path,
    })
}

// --- Responses (SPH-LIB-DEV-088) ---

/// The content of a `uavcan.protocol.GetNodeInfo` response.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeInfo<'a> {
    /// The status of the node.
    pub status: NodeStatus,
    /// The major version of the software.
    pub software_major: u8,
    /// The minor version of the software.
    pub software_minor: u8,
    /// The flags [`SOFTWARE_VCS_COMMIT`] and [`SOFTWARE_IMAGE_CRC`].
    pub optional_field_flags: u8,
    /// The commit of the source of the software.
    pub vcs_commit: u32,
    /// The CRC of the software image.
    pub image_crc: u64,
    /// The major version of the hardware.
    pub hardware_major: u8,
    /// The minor version of the hardware.
    pub hardware_minor: u8,
    /// The unique ID of the hardware.
    pub unique_id: [u8; 16],
    /// The name of the node, at most [`MAX_NODE_NAME`] bytes.
    pub name: &'a [u8],
}

/// Encode a GetNodeInfo response, and give its length. The certificate of authenticity is empty,
/// and the name is the tail array.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
pub fn encode_node_info(info: &NodeInfo<'_>, out: &mut [u8]) -> Option<usize> {
    if info.name.len() > MAX_NODE_NAME {
        return None;
    }
    let mut c = Cursor::new(out);
    c.put(&info.status.encode())?;
    c.put(&[
        info.software_major,
        info.software_minor,
        info.optional_field_flags,
    ])?;
    c.put(&info.vcs_commit.to_le_bytes())?;
    c.put(&info.image_crc.to_le_bytes())?;
    c.put(&[info.hardware_major, info.hardware_minor])?;
    c.put(&info.unique_id)?;
    c.byte(0)?; // certificate_of_authenticity: empty, with its length prefix
    c.put(info.name)?;
    Some(c.finish())
}

/// A decoded or encoded `uavcan.protocol.param.NumericValue`.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumericValue {
    /// No value (union tag 0).
    Empty,
    /// A 64-bit signed integer (union tag 1).
    Int(i64),
    /// A 32-bit float (union tag 2).
    Real(f32),
}

/// The content of a `uavcan.protocol.param.GetSet` response. An empty value with an empty name
/// tells the client that the node holds no such parameter.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GetSetResponse<'a> {
    /// The value of the parameter after the request.
    pub value: ParamValue<'a>,
    /// The default value of the parameter.
    pub default_value: ParamValue<'a>,
    /// The largest valid value.
    pub max_value: NumericValue,
    /// The smallest valid value.
    pub min_value: NumericValue,
    /// The name of the parameter, at most [`MAX_PARAM_NAME`] bytes.
    pub name: &'a [u8],
}

impl GetSetResponse<'_> {
    /// The response for a parameter that the node does not hold.
    pub const UNKNOWN: Self = Self {
        value: ParamValue::Empty,
        default_value: ParamValue::Empty,
        max_value: NumericValue::Empty,
        min_value: NumericValue::Empty,
        name: &[],
    };
}

/// Write a `NumericValue`: the `void6` and the 2-bit tag in one byte, then its payload.
fn put_numeric(c: &mut Cursor<'_>, value: NumericValue) -> Option<()> {
    match value {
        NumericValue::Empty => c.byte(0),
        NumericValue::Int(v) => {
            c.byte(1)?;
            c.put(&v.to_le_bytes())
        }
        NumericValue::Real(v) => {
            c.byte(2)?;
            c.put(&v.to_le_bytes())
        }
    }
}

/// Encode a GetSet response, and give its length: the value, the default value, the maximum and
/// the minimum, each behind the padding that aligns its union tag to a byte, then the name as the
/// tail array.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
pub fn encode_getset_response(r: &GetSetResponse<'_>, out: &mut [u8]) -> Option<usize> {
    if r.name.len() > MAX_PARAM_NAME {
        return None;
    }
    let mut c = Cursor::new(out);
    c.value(r.value)?;
    c.value(r.default_value)?;
    put_numeric(&mut c, r.max_value)?;
    put_numeric(&mut c, r.min_value)?;
    c.put(r.name)?;
    Some(c.finish())
}

/// Encode a RestartNode response: the `bool ok` in the most significant bit of one byte.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
pub fn encode_restart_response(ok: bool) -> [u8; 1] {
    [if ok { 0x80 } else { 0x00 }]
}

/// Encode a BeginFirmwareUpdate response with an error code and an error message as the tail
/// array, and give its length.
///
/// @relation(SPH-LIB-DEV-088, scope=function)
pub fn encode_begin_firmware_update_response(
    error: u8,
    message: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    if message.len() > MAX_ERROR_MESSAGE {
        return None;
    }
    let mut c = Cursor::new(out);
    c.byte(error)?;
    c.put(message)?;
    Some(c.finish())
}

// --- Service transfers (SPH-LIB-DEV-089) and transfer IDs (SPH-LIB-DEV-090) ---

/// A service request addressed to this node.
///
/// @relation(SPH-LIB-DEV-089, scope=function)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServiceRequest<'a> {
    /// The service data-type id.
    pub data_type_id: u8,
    /// The node that sent the request.
    pub source_node_id: u8,
    /// The transfer ID of the request, which the response repeats.
    pub transfer_id: u8,
    /// The priority of the request, which the response repeats.
    pub priority: u8,
    /// The reassembled payload of the request.
    pub payload: &'a [u8],
}

impl ServiceRequest<'_> {
    /// The identifier of the response from `node_id` to this request: the same service and
    /// priority, addressed to the sender. Frame the response with
    /// [`super::encode_service_transfer`] and the [`Self::transfer_id`] of the request.
    ///
    /// @relation(SPH-LIB-DEV-089, scope=function)
    pub fn response_id(&self, node_id: u8) -> ServiceId {
        ServiceId {
            priority: self.priority,
            data_type_id: self.data_type_id,
            request: false,
            dest_node_id: self.source_node_id,
            source_node_id: node_id,
        }
    }
}

/// The receive side of a node: it reassembles the service requests addressed to it, and drops
/// each other frame.
///
/// @relation(SPH-LIB-DEV-089, scope=function)
pub struct NodeReceiver {
    node_id: u8,
    reassembler: Reassembler<NODE_REQUEST_MAX, NODE_REQUEST_SLOTS>,
}

impl NodeReceiver {
    /// A receiver for the node `node_id`.
    pub const fn new(node_id: u8) -> Self {
        Self {
            node_id,
            reassembler: Reassembler::with_capacity(),
        }
    }

    /// The node ID of the receiver.
    pub fn node_id(&self) -> u8 {
        self.node_id
    }

    /// Take one received frame (29-bit `id`, the data bytes with the tail byte last). Give a
    /// complete request when the frame completes a request to this node for a service that the
    /// node serves, with a transfer CRC that agrees with the signature when the request spans
    /// more than one frame. `signature_of` gives the signature of each service that the node
    /// serves, and `None` for each other service.
    ///
    /// @relation(SPH-LIB-DEV-089, scope=function)
    pub fn ingest(
        &mut self,
        id: u32,
        data: &[u8],
        signature_of: impl Fn(u8) -> Option<u64>,
    ) -> Option<ServiceRequest<'_>> {
        let service = ServiceId::parse(id)?;
        if !service.request || service.dest_node_id != self.node_id {
            return None;
        }
        let signature = signature_of(service.data_type_id)?;
        let transfer = self.reassembler.ingest_service(id, data)?;
        if let Some(crc) = transfer.crc {
            if crc != transfer_crc(signature, transfer.payload) {
                return None;
            }
        }
        Some(ServiceRequest {
            data_type_id: service.data_type_id,
            source_node_id: service.source_node_id,
            transfer_id: transfer.transfer_id,
            priority: service.priority,
            payload: transfer.payload,
        })
    }
}

/// The transfer ID counter of one broadcast data type.
///
/// @relation(SPH-LIB-DEV-090, scope=function)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferIdCounter(u8);

impl TransferIdCounter {
    /// Give the transfer ID of the next transfer, and advance the counter by one, modulo 32.
    ///
    /// @relation(SPH-LIB-DEV-090, scope=function)
    pub fn take(&mut self) -> u8 {
        let current = self.0;
        self.0 = (self.0 + 1) & TRANSFER_ID_MASK;
        current
    }
}

#[cfg(test)]
mod tests;
