// @relation(SPH-LIB-DEV-004, SPH-LIB-DEV-003, SPH-LIB-DEV-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! DroneCAN (UAVCAN v0) transfer layer over classic CAN.
//!
//! Runtime-agnostic framing: parse the 29-bit message CAN identifier and the tail
//! byte, reassemble single- and multi-frame transfers, and validate the
//! multi-frame transfer CRC (CRC-16/CCITT-FALSE seeded by the data-type
//! signature). It carries no bus types (SPH-LIB-DEV-001); the platform glue moves frames
//! to and from the FDCAN peripheral. The DSDL message decoders live in
//! [`messages`].
//!
//! Wire facts (from libcanard): the message identifier packs `priority[28:24]`,
//! `data-type-id[23:8]`, `service-not-message[7]=0`, `source-node-id[6:0]`. The tail
//! byte is `start[7] | end[6] | toggle[5] | transfer-id[4:0]`. A multi-frame
//! transfer prepends a 2-byte CRC (little-endian) to the first frame; single-frame
//! transfers carry no CRC. The CRC seeds with the 8 signature bytes LSB-first,
//! then the reassembled payload.

#[cfg(any(feature = "synth", feature = "dronecan_node"))]
pub mod broadcast;
pub mod messages;
#[cfg(feature = "dronecan_node")]
pub mod node;
#[cfg(feature = "synth")]
pub mod synth;

/// Largest reassembled transfer payload the host node handles.
#[cfg(not(kani))]
const MAX_PAYLOAD: usize = 128;

/// Concurrent multi-frame transfers the reassembler tracks. Several nodes broadcast
/// at once — four ESCs, the GNSS module, the sensor node — and the bus arbitrates
/// per frame, so their frames interleave and a transfer must survive another node's
/// frames landing in the middle of it. Single-frame transfers complete within one
/// call and never occupy a slot, so this bounds only the multi-frame senders.
#[cfg(not(kani))]
const REASSEMBLY_SLOTS: usize = 8;

// Proof geometry. The reassembler's shape is what the bounded proof pays for: the slot
// index is symbolic, so every field write becomes a case split across the table, and
// `Slot::push` copies at a symbolic offset into each buffer. At the shipped sizes the
// harness cannot reach either boundary — three frames carry at most nineteen payload
// bytes into a 128-byte buffer and claim at most three of eight slots — so the full-buffer
// and all-slots-busy branches are dead, and CBMC pays for state the proof cannot use.
// Sized here so both boundaries are reachable within the frame budget, which makes the
// proof cover more of the code, not less, and keeps it inside a runner. Neither constant
// is part of any interface, and no property below depends on their value.
#[cfg(kani)]
const MAX_PAYLOAD: usize = 16;
#[cfg(kani)]
const REASSEMBLY_SLOTS: usize = 2;

// --- CRC-16/CCITT-FALSE (poly 0x1021, init 0xFFFF), the DroneCAN transfer CRC ---

fn crc_add_byte(mut crc: u16, byte: u8) -> u16 {
    crc ^= (byte as u16) << 8;
    let mut i = 0;
    while i < 8 {
        crc = if crc & 0x8000 != 0 {
            (crc << 1) ^ 0x1021
        } else {
            crc << 1
        };
        i += 1;
    }
    crc
}

fn crc_add(mut crc: u16, bytes: &[u8]) -> u16 {
    for &b in bytes {
        crc = crc_add_byte(crc, b);
    }
    crc
}

/// The transfer CRC over a multi-frame payload: seed with the 8 data-type
/// signature bytes (LSB-first), then the payload.
pub fn transfer_crc(signature: u64, payload: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    let mut i = 0;
    while i < 8 {
        crc = crc_add_byte(crc, (signature >> (8 * i)) as u8);
        i += 1;
    }
    crc_add(crc, payload)
}

// --- Identifier + tail byte ---

/// Fields of a UAVCAN v0 message-frame CAN identifier (29-bit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MessageId {
    /// Transfer priority, 5 bits; a lower value wins arbitration.
    pub priority: u8,
    /// Message data-type id, 16 bits.
    pub data_type_id: u16,
    /// Node id of the sender, 7 bits.
    pub source_node_id: u8,
}

impl MessageId {
    /// Parse a 29-bit identifier; returns `None` for a service frame (bit 7 set).
    pub fn parse(id: u32) -> Option<Self> {
        if (id >> 7) & 1 != 0 {
            return None;
        }
        Some(Self {
            priority: ((id >> 24) & 0x1F) as u8,
            data_type_id: ((id >> 8) & 0xFFFF) as u16,
            source_node_id: (id & 0x7F) as u8,
        })
    }

    /// Build the 29-bit identifier (service-not-message = 0).
    pub fn to_raw(&self) -> u32 {
        ((self.priority as u32 & 0x1F) << 24)
            | ((self.data_type_id as u32) << 8)
            | (self.source_node_id as u32 & 0x7F)
    }
}

/// Fields of a UAVCAN v0 service-frame CAN identifier (29-bit). Unlike a message
/// frame, the data-type id is 8 bits and the frame carries a request/response flag
/// and a destination node (libcanard layout: `priority[28:24]`, `data-type-id[23:16]`,
/// `request-not-response[15]`, `destination[14:8]`, `service-not-message[7]=1`, `source[6:0]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServiceId {
    /// Transfer priority, 5 bits; a lower value wins arbitration.
    pub priority: u8,
    /// Service data-type id, 8 bits.
    pub data_type_id: u8,
    /// `true` for a request, `false` for a response.
    pub request: bool,
    /// Node id of the addressee, 7 bits.
    pub dest_node_id: u8,
    /// Node id of the sender, 7 bits.
    pub source_node_id: u8,
}

impl ServiceId {
    /// Parse a 29-bit identifier; returns `None` for a message frame (bit 7 clear).
    pub fn parse(id: u32) -> Option<Self> {
        if (id >> 7) & 1 == 0 {
            return None;
        }
        Some(Self {
            priority: ((id >> 24) & 0x1F) as u8,
            data_type_id: ((id >> 16) & 0xFF) as u8,
            request: ((id >> 15) & 1) != 0,
            dest_node_id: ((id >> 8) & 0x7F) as u8,
            source_node_id: (id & 0x7F) as u8,
        })
    }

    /// Build the 29-bit identifier (service-not-message = 1).
    pub fn to_raw(&self) -> u32 {
        ((self.priority as u32 & 0x1F) << 24)
            | ((self.data_type_id as u32) << 16)
            | ((self.request as u32) << 15)
            | ((self.dest_node_id as u32 & 0x7F) << 8)
            | (1 << 7)
            | (self.source_node_id as u32 & 0x7F)
    }
}

fn tail_byte(sot: bool, eot: bool, toggle: bool, transfer_id: u8) -> u8 {
    ((sot as u8) << 7) | ((eot as u8) << 6) | ((toggle as u8) << 5) | (transfer_id & 0x1F)
}

struct Tail {
    sot: bool,
    eot: bool,
    toggle: bool,
    transfer_id: u8,
}

impl Tail {
    fn parse(b: u8) -> Self {
        Self {
            sot: b & 0x80 != 0,
            eot: b & 0x40 != 0,
            toggle: b & 0x20 != 0,
            transfer_id: b & 0x1F,
        }
    }
}

// --- Reassembly ---

/// A completed transfer. `crc` is `Some` only for multi-frame transfers; the
/// caller validates it against [`transfer_crc`] for the known data type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transfer<'a> {
    /// Data-type id of the transfer; a service id is widened from 8 bits.
    pub data_type_id: u16,
    /// Node id of the sender.
    pub source_node_id: u8,
    /// Transfer id, 5 bits, from the tail byte.
    pub transfer_id: u8,
    /// Reassembled payload, without the tail bytes and the transfer CRC.
    pub payload: &'a [u8],
    /// Transfer CRC that the first frame carried.
    pub crc: Option<u16>,
}

/// One transfer being reassembled, with a fixed payload buffer of `N` bytes.
struct Slot<const N: usize> {
    buf: [u8; N],
    len: usize,
    active: bool,
    toggle: bool,
    data_type_id: u16,
    source_node_id: u8,
    transfer_id: u8,
    crc: Option<u16>,
    /// Frame counter value when this slot was last fed, for evicting the stalest.
    stamp: u32,
}

impl<const N: usize> Slot<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
            active: false,
            toggle: false,
            data_type_id: 0,
            source_node_id: 0,
            transfer_id: 0,
            crc: None,
            stamp: 0,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> Option<()> {
        if self.len + bytes.len() > self.buf.len() {
            self.active = false;
            return None;
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Some(())
    }

    /// Open the slot on the first frame of a transfer. A first frame with toggle 1, or a
    /// multi-frame first frame too short for the transfer CRC, closes the slot.
    fn start(
        &mut self,
        data_type_id: u16,
        source_node_id: u8,
        tail: &Tail,
        payload: &[u8],
    ) -> Option<()> {
        self.active = true;
        self.len = 0;
        self.toggle = false;
        self.data_type_id = data_type_id;
        self.source_node_id = source_node_id;
        self.transfer_id = tail.transfer_id;
        if tail.toggle {
            self.active = false; // first frame toggle must be 0
            return None;
        }
        if tail.eot {
            self.crc = None; // single-frame: no transfer CRC
            return self.push(payload);
        }
        if payload.len() < 2 {
            self.active = false;
            return None;
        }
        self.crc = Some(u16::from_le_bytes([payload[0], payload[1]]));
        self.push(&payload[2..])
    }

    /// Add a continuation frame to the open transfer. A toggle bit out of sequence closes
    /// the slot.
    fn resume(&mut self, tail: &Tail, payload: &[u8]) -> Option<()> {
        self.toggle = !self.toggle;
        if tail.toggle != self.toggle {
            self.active = false;
            return None;
        }
        self.push(payload)
    }
}

/// Transfer reassembler tracking several concurrent transfers, keyed on (source
/// node, data type, transfer id). Frames must arrive in order *within* a transfer,
/// which holds for any single node; transfers from different nodes interleave
/// freely, as they do on a shared bus. A framing error resets only the transfer it
/// belongs to.
///
/// `N` is the largest payload that one slot holds, and `S` the number of slots. A transfer longer
/// than `N` is dropped. [`Reassembler::new`] gives the sizes of a host node; a node that serves a
/// longer request takes its own sizes with [`Reassembler::with_capacity`].
pub struct Reassembler<const N: usize = MAX_PAYLOAD, const S: usize = REASSEMBLY_SLOTS> {
    slots: [Slot<N>; S],
    /// Monotonic frame counter; the source of slot stamps.
    stamp: u32,
    evicted: u32,
}

impl Default for Reassembler {
    fn default() -> Self {
        Self::new()
    }
}

impl Reassembler {
    /// A reassembler of a host node, with every slot free.
    pub const fn new() -> Self {
        Self::with_capacity()
    }
}

impl<const N: usize, const S: usize> Reassembler<N, S> {
    /// A reassembler of `S` slots of `N` bytes, with every slot free.
    pub const fn with_capacity() -> Self {
        Self {
            slots: [const { Slot::new() }; S],
            stamp: 0,
            evicted: 0,
        }
    }

    /// Partial transfers dropped because every slot was busy — the bus carries more
    /// concurrent multi-frame senders than `S`.
    pub fn evictions(&self) -> u32 {
        self.evicted
    }

    /// The slot holding this transfer, if it is still in progress.
    fn find(&self, data_type_id: u16, source_node_id: u8, transfer_id: u8) -> Option<usize> {
        self.slots.iter().position(|s| {
            s.active
                && s.data_type_id == data_type_id
                && s.source_node_id == source_node_id
                && s.transfer_id == transfer_id
        })
    }

    /// A slot for a transfer that is just starting: the one this sender already
    /// holds, else a free one, else the stalest. A sender that stops mid-transfer
    /// would otherwise hold its slot forever.
    fn claim(&mut self, data_type_id: u16, source_node_id: u8) -> Option<usize> {
        let same = self.slots.iter().position(|s| {
            s.active && s.data_type_id == data_type_id && s.source_node_id == source_node_id
        });
        if let Some(i) = same {
            return Some(i);
        }
        if let Some(i) = self.slots.iter().position(|s| !s.active) {
            return Some(i);
        }
        self.evicted = self.evicted.wrapping_add(1);
        // Age by wrapping difference, so the counter rolling over picks no wrong slot.
        let now = self.stamp;
        (0..self.slots.len()).max_by_key(|&i| now.wrapping_sub(self.slots[i].stamp))
    }

    /// Ingest one message frame (29-bit `id`, 1..=8 data bytes incl. the tail byte).
    /// Returns the completed [`Transfer`] when the end-of-transfer frame arrives.
    pub fn ingest(&mut self, id: u32, data: &[u8]) -> Option<Transfer<'_>> {
        let msg = MessageId::parse(id)?;
        self.ingest_keyed(msg.data_type_id, msg.source_node_id, data)
    }

    /// Ingest one service frame (request or response). The (8-bit) service data-type
    /// id and source node key the reassembly exactly as for a message frame.
    pub fn ingest_service(&mut self, id: u32, data: &[u8]) -> Option<Transfer<'_>> {
        let svc = ServiceId::parse(id)?;
        self.ingest_keyed(svc.data_type_id as u16, svc.source_node_id, data)
    }

    /// Reassembly keyed on a pre-parsed (data-type id, source node) — shared by the
    /// message and service paths. Frames must arrive in order for a given source.
    fn ingest_keyed(
        &mut self,
        data_type_id: u16,
        source_node_id: u8,
        data: &[u8],
    ) -> Option<Transfer<'_>> {
        if data.is_empty() {
            return None;
        }
        let tail = Tail::parse(data[data.len() - 1]);
        let payload = &data[..data.len() - 1];

        self.stamp = self.stamp.wrapping_add(1);
        let stamp = self.stamp;

        // A stray continuation frame — one whose transfer was never started here, or
        // was already evicted — finds no slot and is dropped on its own, without
        // disturbing anyone else's transfer.
        let i = if tail.sot {
            self.claim(data_type_id, source_node_id)?
        } else {
            self.find(data_type_id, source_node_id, tail.transfer_id)?
        };
        let slot = &mut self.slots[i];
        slot.stamp = stamp;

        if tail.sot {
            slot.start(data_type_id, source_node_id, &tail, payload)?;
        } else {
            slot.resume(&tail, payload)?;
        }

        if tail.eot {
            slot.active = false;
            Some(Transfer {
                data_type_id: slot.data_type_id,
                source_node_id: slot.source_node_id,
                transfer_id: slot.transfer_id,
                payload: &slot.buf[..slot.len],
                crc: slot.crc,
            })
        } else {
            None
        }
    }
}

// --- Encoding (TX side: NodeStatus heartbeat, and the loopback self-test) ---

/// One CAN frame ready to transmit.
#[derive(Clone, Copy)]
pub struct FrameBuf {
    /// The 29-bit extended CAN identifier.
    pub id: u32,
    /// The data bytes, with the tail byte last; bytes past `len` are zero.
    pub data: [u8; 8],
    /// The number of data bytes in use, 1 to 8.
    pub len: u8,
}

impl FrameBuf {
    /// The data bytes in use, with the tail byte last.
    pub fn payload(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}

/// Split a transfer `payload` into CAN frames under a pre-built 29-bit identifier
/// `id`, written into `out`; returns the frame count (0 if `out` is too small).
/// Single-frame when the payload fits in 7 bytes, otherwise multi-frame with the
/// 2-byte transfer CRC (seeded by `signature`) in the first frame. Shared by the
/// message ([`encode_transfer`]) and service ([`encode_service_transfer`]) paths.
fn encode_framed(
    id: u32,
    transfer_id: u8,
    signature: u64,
    payload: &[u8],
    out: &mut [FrameBuf],
) -> usize {
    if out.is_empty() {
        return 0;
    }
    let tid = transfer_id & 0x1F;

    if payload.len() <= 7 {
        let mut d = [0u8; 8];
        d[..payload.len()].copy_from_slice(payload);
        d[payload.len()] = tail_byte(true, true, false, tid);
        out[0] = FrameBuf {
            id,
            data: d,
            len: (payload.len() + 1) as u8,
        };
        return 1;
    }

    let crc = transfer_crc(signature, payload);
    let mut frame = 0;
    let mut off = 0;
    let mut toggle = false;

    // First frame: CRC (little-endian) + up to 5 payload bytes.
    let mut d = [0u8; 8];
    d[0] = (crc & 0xFF) as u8;
    d[1] = (crc >> 8) as u8;
    let n = core::cmp::min(5, payload.len());
    d[2..2 + n].copy_from_slice(&payload[..n]);
    off += n;
    d[2 + n] = tail_byte(true, off >= payload.len(), toggle, tid);
    out[frame] = FrameBuf {
        id,
        data: d,
        len: (2 + n + 1) as u8,
    };
    frame += 1;

    while off < payload.len() {
        if frame >= out.len() {
            return 0; // out too small for the whole transfer
        }
        toggle = !toggle;
        let mut d = [0u8; 8];
        let n = core::cmp::min(7, payload.len() - off);
        d[..n].copy_from_slice(&payload[off..off + n]);
        off += n;
        d[n] = tail_byte(false, off >= payload.len(), toggle, tid);
        out[frame] = FrameBuf {
            id,
            data: d,
            len: (n + 1) as u8,
        };
        frame += 1;
    }
    frame
}

/// Split a message transfer addressed by `id` into CAN frames (see `encode_framed`).
pub fn encode_transfer(
    id: MessageId,
    transfer_id: u8,
    signature: u64,
    payload: &[u8],
    out: &mut [FrameBuf],
) -> usize {
    encode_framed(id.to_raw(), transfer_id, signature, payload, out)
}

/// Split a service transfer addressed by `id` into CAN frames (see
/// `encode_framed`). The multi-frame case carries the transfer CRC seeded by the
/// service's data-type `signature` — for the parameter client that is
/// [`GETSET_SIGNATURE`]. [`encode_service_request`] stays the single-frame fast path.
pub fn encode_service_transfer(
    id: ServiceId,
    transfer_id: u8,
    signature: u64,
    payload: &[u8],
    out: &mut [FrameBuf],
) -> usize {
    encode_framed(id.to_raw(), transfer_id, signature, payload, out)
}

// --- NodeStatus (the heartbeat that makes the host a DroneCAN node) ---

/// uavcan.protocol.NodeStatus data-type id; broadcast at ~1 Hz by every node.
pub const NODE_STATUS_ID: u16 = 341;
/// NodeStatus data-type signature. Unused for the single-frame NodeStatus (which
/// carries no transfer CRC) but kept for completeness.
pub const NODE_STATUS_SIGNATURE: u64 = 0x0F08_68D0_C1A7_C6F1;

/// NodeStatus health (uavcan.protocol.NodeStatus.HEALTH_*).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodeHealth {
    /// HEALTH_OK: the node works normally.
    Ok = 0,
    /// HEALTH_WARNING: the node works, with a minor fault.
    Warning = 1,
    /// HEALTH_ERROR: the node has a major fault.
    Error = 2,
    /// HEALTH_CRITICAL: the node has a fatal fault.
    Critical = 3,
}

/// NodeStatus mode (uavcan.protocol.NodeStatus.MODE_*).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodeMode {
    /// MODE_OPERATIONAL: normal operation.
    Operational = 0,
    /// MODE_INITIALIZATION: the node starts up.
    Initialization = 1,
    /// MODE_MAINTENANCE: the node is in maintenance or calibration.
    Maintenance = 2,
    /// MODE_SOFTWARE_UPDATE: the node updates its software.
    SoftwareUpdate = 3,
    /// MODE_OFFLINE: the node goes off the bus.
    Offline = 7,
}

/// Encode a `uavcan.protocol.NodeStatus` payload (7 bytes, single-frame): uptime
/// (u32 LE), then health/mode/sub_mode bit-packed. UAVCAN v0 packs bit fields
/// MSB-first (the first field takes the most significant bits), so byte 4 =
/// (health << 6) | (mode << 3) | sub_mode; sub_mode and the trailing
/// vendor_specific_status_code are left zero.
pub fn encode_node_status(uptime_sec: u32, health: NodeHealth, mode: NodeMode) -> [u8; 7] {
    let mut p = [0u8; 7];
    p[0..4].copy_from_slice(&uptime_sec.to_le_bytes());
    p[4] = ((health as u8 & 0x3) << 6) | ((mode as u8 & 0x7) << 3);
    p
}

// --- uavcan.equipment.esc.RawCommand (propulsion command TX) ---

/// esc.RawCommand data-type id (broadcast).
pub const ESC_RAWCOMMAND_ID: u16 = 1030;
/// esc.RawCommand signature. Seeds a multi-frame transfer CRC only; unused for the
/// single-frame case (<= 4 ESCs = 7 bytes), so it does not affect the commands the
/// host node broadcasts and is not transmitted with them.
pub const ESC_RAWCOMMAND_SIGNATURE: u64 = 0x217F_5C87_D7EC_951D;

/// Encode a `uavcan.equipment.esc.RawCommand` payload: the `int14[<=20] cmd` array,
/// one 14-bit signed setpoint per ESC indexed by ESC index. Four setpoints pack to
/// exactly 7 bytes (single-frame). Returns the number of payload bytes written.
///
/// Laid out by the same writer the decoders read back through, rather than by an
/// accumulator of its own. A sub-byte field is not simply "MSB-first": libcanard
/// splits the value into bytes least-significant first and lays each of those out
/// most-significant-bit first, which is not the same as running all fourteen bits
/// out in order. Two spellings of the layout in one crate is two chances to write
/// it, and this is the only message the host node transmits with a field narrow enough
/// for the difference to show.
///
/// @relation(SPH-LIB-DEV-004, scope=function)
pub fn encode_esc_raw_command(cmd: &[i16], out: &mut [u8]) -> usize {
    let bits = cmd.len() * 14;
    let bytes = bits.div_ceil(8);
    let n = bytes.min(out.len());
    out[..n].fill(0);
    for (i, &v) in cmd.iter().enumerate() {
        // A setpoint that does not fit whole is dropped, not clipped. Half of a
        // fourteen-bit field is a different setpoint rather than a smaller one, and
        // an ESC would obey it. The caller sizes `out` for the count it commands, so
        // this is reached only by a caller that got that wrong.
        if (i + 1) * 14 > n * 8 {
            break;
        }
        let _ = messages::write_scalar_at(&mut out[..n], i * 14, 14, v as u16 as u64 & 0x3FFF);
    }
    n
}

// --- uavcan.equipment.safety.ArmingStatus (ESC arming gate) ---

/// ArmingStatus data-type id (broadcast). Per its DSDL, "some nodes may refuse to
/// operate unless the system is fully armed" — DroneCAN ESCs will not spin without
/// receiving STATUS_FULLY_ARMED, so the host node must broadcast this to command them.
pub const ARMING_STATUS_ID: u16 = 1100;
/// Signature seeds a multi-frame transfer CRC; unused for the single-byte,
/// single-frame ArmingStatus.
pub const ARMING_STATUS_SIGNATURE: u64 = 0x0000_0000_0000_0000;
/// uavcan.equipment.safety.ArmingStatus.STATUS_DISARMED.
pub const ARMING_STATUS_DISARMED: u8 = 0;
/// uavcan.equipment.safety.ArmingStatus.STATUS_FULLY_ARMED.
pub const ARMING_STATUS_FULLY_ARMED: u8 = 255;

/// Encode a `uavcan.equipment.safety.ArmingStatus` payload (1 byte).
pub fn encode_arming_status(armed: bool) -> [u8; 1] {
    [if armed {
        ARMING_STATUS_FULLY_ARMED
    } else {
        ARMING_STATUS_DISARMED
    }]
}

// --- uavcan.equipment.actuator.ArrayCommand (discrete actuator command TX) ---

/// actuator.ArrayCommand data-type id (broadcast). Delivery is by actuator index,
/// so the command reaches whichever node owns that index rather than being
/// addressed to a node (SPH-LIB-DEV-004).
pub const ARRAY_COMMAND_ID: u16 = 1010;
/// Signature seeds a multi-frame transfer CRC only; the host node broadcasts a
/// single Command (4 bytes = single-frame, no transfer CRC), so it is unused and
/// not transmitted — left zero rather than carrying a possibly-wrong constant.
pub const ARRAY_COMMAND_SIGNATURE: u64 = 0x0000_0000_0000_0000;
/// actuator.Command.command_type COMMAND_TYPE_UNITLESS. The catapult release is
/// carried unitless (release +1.0, hold -1.0), not as raw PWM.
pub const ACTUATOR_COMMAND_TYPE_UNITLESS: u8 = 0;

/// Encode a single-command `uavcan.equipment.actuator.ArrayCommand` payload: one
/// `Command { actuator_id: u8, command_type: u8, command_value: float16 }`, four
/// bytes, single-frame. `value` is a unitless setpoint — the host node drives the
/// catapult with +1.0 (release) and -1.0 (hold) on actuator index 16 (SPH-LIB-DEV-004).
/// Returns the number of payload bytes written (0 if `out` is too small).
/// @relation(SPH-LIB-DEV-004, scope=function)
pub fn encode_array_command(actuator_id: u8, value: f32, out: &mut [u8]) -> usize {
    if out.len() < 4 {
        return 0;
    }
    out[0] = actuator_id;
    out[1] = ACTUATOR_COMMAND_TYPE_UNITLESS;
    let h = messages::f32_to_f16(value).to_le_bytes();
    out[2] = h[0];
    out[3] = h[1];
    4
}

// --- uavcan.protocol.param.GetSet (the parameter client) ---

/// GetSet service data-type id.
pub const GETSET_SERVICE_ID: u8 = 11;
/// GetSet signature; it seeds the transfer CRC of a multi-frame response.
pub const GETSET_SIGNATURE: u64 = 0xA7B6_22F9_39D1_A4D5;

/// Build a single-frame service request: `payload` (<= 7 bytes) plus the tail byte
/// (start+end, toggle 0, `transfer_id`), addressed by `id`. The frame is a request
/// whatever the `request` flag of `id` holds.
pub fn encode_service_request(id: ServiceId, transfer_id: u8, payload: &[u8]) -> Option<FrameBuf> {
    if payload.len() > 7 {
        return None;
    }
    let id = ServiceId {
        request: true,
        ..id
    }
    .to_raw();
    let mut data = [0u8; 8];
    data[..payload.len()].copy_from_slice(payload);
    data[payload.len()] = tail_byte(true, true, false, transfer_id);
    Some(FrameBuf {
        id,
        data,
        len: (payload.len() + 1) as u8,
    })
}

/// Encode a GetSet.Request that reads a parameter by index: `uint13 index`, an
/// empty `Value` (union tag 0), and an empty `name` (tail array). Two bytes: the
/// low 8 index bits in byte 0, the high 5 index bits in byte 1 bits `[7:3]`, and the
/// Value union tag in byte 1 bits `[2:0]` (zero for Empty).
pub fn encode_getset_request_by_index(index: u16) -> [u8; 2] {
    [(index & 0xFF) as u8, (((index >> 8) & 0x1F) << 3) as u8]
}

/// Encode a GetSet.Request that *sets* a parameter by name: `uint13 index` (which
/// the node ignores when `name` is non-empty), the `Value` union tag + payload to
/// write, then `name` as the trailing tail array. Layout mirrors the read case —
/// byte 0 is the low index bits, byte 1 the high 5 index bits `[7:3]` and the Value
/// union tag `[2:0]` — then the byte-aligned value payload, then the name. Returns
/// the payload length written to `buf`, or `None` if `buf` is too small.
///
/// The node echoes the written value in its GetSet.Response, so a set followed by
/// the response is its own read-back confirmation (no separate read needed).
///
/// @relation(SPH-LIB-DEV-004, SPH-LIB-DEV-001, scope=function)
pub fn encode_getset_request_set(
    index: u16,
    value: ParamValue,
    name: &[u8],
    buf: &mut [u8],
) -> Option<usize> {
    if buf.len() < 2 {
        return None;
    }
    buf[0] = (index & 0xFF) as u8;
    buf[1] = ((((index >> 8) & 0x1F) << 3) as u8) | value_tag(&value);
    let mut i = write_value_payload(buf, 2, value)?;
    buf.get_mut(i..i + name.len())?.copy_from_slice(name);
    i += name.len();
    Some(i)
}

/// The 3-bit union tag of a `Value`.
fn value_tag(value: &ParamValue<'_>) -> u8 {
    match value {
        ParamValue::Empty => 0,
        ParamValue::Int(_) => 1,
        ParamValue::Real(_) => 2,
        ParamValue::Bool(_) => 3,
        ParamValue::Str(_) => 4,
    }
}

/// Write the byte-aligned payload of a `Value` at byte `at`, after its tag, and give the index
/// after it. The inverse of the payload half of `read_value`; the request encoder and the
/// response encoder of a node both write through here, so the layout has one spelling.
fn write_value_payload(buf: &mut [u8], at: usize, value: ParamValue<'_>) -> Option<usize> {
    let mut i = at;
    match value {
        ParamValue::Empty => {}
        ParamValue::Int(v) => {
            buf.get_mut(i..i + 8)?.copy_from_slice(&v.to_le_bytes());
            i += 8;
        }
        ParamValue::Real(v) => {
            buf.get_mut(i..i + 4)?.copy_from_slice(&v.to_le_bytes());
            i += 4;
        }
        ParamValue::Bool(v) => {
            *buf.get_mut(i)? = v as u8;
            i += 1;
        }
        ParamValue::Str(s) => {
            // string_value is a `uint8[<=128]` dynamic array: a 1-byte length
            // prefix (matching the read side), then the bytes.
            *buf.get_mut(i)? = s.len() as u8;
            i += 1;
            buf.get_mut(i..i + s.len())?.copy_from_slice(s);
            i += s.len();
        }
    }
    Some(i)
}

/// A decoded `uavcan.protocol.param.Value` (the variant the node returned).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamValue<'a> {
    /// No value (union tag 0).
    Empty,
    /// A 64-bit signed integer (union tag 1).
    Int(i64),
    /// A 32-bit float (union tag 2).
    Real(f32),
    /// A boolean (union tag 3).
    Bool(bool),
    /// A byte string of up to 128 bytes (union tag 4).
    Str(&'a [u8]),
}

/// A decoded GetSet.Response: the parameter's value and name. An empty name with
/// an `Empty` value means "no such parameter" (the end of an index enumeration).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GetSetResponse<'a> {
    /// The value of the parameter.
    pub value: ParamValue<'a>,
    /// The name of the parameter, without a terminator.
    pub name: &'a [u8],
}

/// Read one `Value` union: a `void5` + 3-bit tag byte (MSB-first, so the void is
/// the high 5 bits and the tag the low 3), then the byte-aligned payload. Advances
/// `i` past the field.
fn read_value<'a>(p: &'a [u8], i: &mut usize) -> Option<ParamValue<'a>> {
    let tag = *p.get(*i)? & 0x7;
    *i += 1;
    match tag {
        0 => Some(ParamValue::Empty),
        1 => {
            let v = i64::from_le_bytes(p.get(*i..*i + 8)?.try_into().ok()?);
            *i += 8;
            Some(ParamValue::Int(v))
        }
        2 => {
            let v = f32::from_le_bytes(p.get(*i..*i + 4)?.try_into().ok()?);
            *i += 4;
            Some(ParamValue::Real(v))
        }
        3 => {
            let v = *p.get(*i)?;
            *i += 1;
            Some(ParamValue::Bool(v != 0))
        }
        4 => {
            let len = *p.get(*i)? as usize;
            *i += 1;
            let s = p.get(*i..*i + len)?;
            *i += len;
            Some(ParamValue::Str(s))
        }
        _ => None,
    }
}

/// Skip one `NumericValue` union: a `void6` + 2-bit tag byte (MSB-first, tag in the
/// low 2 bits), then its payload.
fn skip_numeric(p: &[u8], i: &mut usize) -> Option<()> {
    let tag = *p.get(*i)? & 0x3;
    *i += 1;
    match tag {
        0 => Some(()),
        1 => {
            *i += 8;
            Some(())
        }
        2 => {
            *i += 4;
            Some(())
        }
        _ => None,
    }
}

/// Decode a `uavcan.protocol.param.GetSet.Response`. The `void5`/`void6` padding in
/// the DSDL aligns every union tag to a byte boundary, so the layout is byte-aligned:
/// value, default_value, max_value, min_value, then the name (tail array). Only the
/// value and name are returned; the defaults/bounds are skipped.
pub fn decode_getset_response(p: &[u8]) -> Option<GetSetResponse<'_>> {
    let mut i = 0usize;
    let value = read_value(p, &mut i)?;
    let _default = read_value(p, &mut i)?;
    skip_numeric(p, &mut i)?; // max_value
    skip_numeric(p, &mut i)?; // min_value
    let name = p.get(i..)?;
    Some(GetSetResponse { value, name })
}

// Bounded model-checking proofs (Kani, HA-PANIC-EVIDENCE): the reassembler ingests untrusted CAN
// frames, and the identifier codecs are pure bit-field logic — ideal roundtrip targets.
#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
