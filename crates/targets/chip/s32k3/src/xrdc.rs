// @relation(SPH-PORT-076, SPH-CHIP-S32K3-011, SPH-CHIP-S32K3-012, SPH-CHIP-S32K3-013, SPH-BLD-042, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The plan of the XRDC of the S32K358: the domain of each bus master, and the memory region
//! descriptors that give each domain its memory (SPH-PORT-076, S32K3 reference manual, chapter 19).
//!
//! The cores are in domain 0, the eDMA in domain 1, and the Ethernet MAC and the SD host controller
//! in domain 2. Domain 3 belongs to the security engine (SPH-CHIP-S32K3-011). Domain 0 reaches the
//! whole SRAM, the TCM backdoor and the flash; a DMA domain reaches only the DMA buffers of its bus
//! masters (SPH-CHIP-S32K3-012).

/// An XRDC domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// Domain 0: the cores.
    Cores,
    /// Domain 1: the eDMA.
    Dma,
    /// Domain 2: the Ethernet MAC and the SD host controller.
    Peripheral,
}

impl Domain {
    /// The domain identifier.
    pub const fn id(self) -> u32 {
        if let Domain::Dma = self {
            return 1;
        }
        if let Domain::Peripheral = self {
            return 2;
        }
        0
    }
}

/// Gives the domain of a bus master as the family names it, or `None` for a name that the chip layer
/// does not know (SPH-CHIP-S32K3-011). The GMAC has the name of its peripheral, `eth`, so that the
/// build tool binds its DMA buffer to the owner of `eth` (SPH-PORT-045).
pub const fn master_domain(name: &str) -> Option<Domain> {
    if hs_sophron_shim_core::same_name(name, "edma") {
        return Some(Domain::Dma);
    }
    let gmac = hs_sophron_shim_core::same_name(name, "eth");
    let usdhc = hs_sophron_shim_core::same_name(name, "usdhc");
    if gmac || usdhc {
        return Some(Domain::Peripheral);
    }
    None
}

/// Gives the domain of a bus master that the list of DMA buffers names in its bytes, or `None`
/// for a name that is not UTF-8 or that the chip layer does not know.
const fn master_domain_of(name: &[u8]) -> Option<Domain> {
    let Ok(name) = core::str::from_utf8(name) else {
        return None;
    };
    master_domain(name)
}

/// Why the list of DMA buffers of the kernel image gives no buffers of the XRDC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListError {
    /// The list does not hold the layout of SPH-BLD-042, or holds another number of entries.
    Malformed,
    /// An entry names a bus master that the chip layer gives no domain.
    UnknownMaster,
}

/// Gives the number of DMA buffers of the list of DMA buffers of the kernel image, or `None` when
/// the list does not hold the layout of SPH-BLD-042.
pub const fn dma_buffer_count(list: &[u8]) -> Option<usize> {
    hs_sophron_table::dma_count(list)
}

/// Gives the `N` DMA buffers of the list of DMA buffers of the kernel image, each with the domain
/// of its bus master (SPH-BLD-042, SPH-CHIP-S32K3-011). The kernel calls it in the initialiser of a
/// static, so that the build stops at a list that the chip layer cannot use.
///
/// # Errors
///
/// Gives [`ListError::Malformed`] for bytes that are not a list of `N` entries, and
/// [`ListError::UnknownMaster`] for a bus master that the chip layer does not know.
pub const fn dma_buffers<const N: usize>(list: &[u8]) -> Result<[Buffer; N], ListError> {
    let mut buffers = [Buffer {
        base: 0,
        size: 0,
        domain: Domain::Cores,
    }; N];
    let Some(count) = hs_sophron_table::dma_count(list) else {
        return Err(ListError::Malformed);
    };
    if count != N {
        return Err(ListError::Malformed);
    }
    let mut index = 0;
    let mut rest = buffers.as_mut_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one buffer of `rest`.
    while let Some((slot, tail)) = rest.split_first_mut() {
        let Some(entry) = hs_sophron_table::dma_entry(list, index) else {
            return Err(ListError::Malformed);
        };
        let Some(domain) = master_domain_of(entry.master) else {
            return Err(ListError::UnknownMaster);
        };
        *slot = Buffer {
            base: entry.base,
            size: entry.size,
            domain,
        };
        index = index.saturating_add(1);
        rest = tail;
    }
    Ok(buffers)
}

/// A memory region controller of the XRDC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    /// MRC0: the program flash.
    Flash,
    /// MRC1: SRAM0 and SRAM1.
    Sram01,
    /// MRC3: SRAM2 and the TCM backdoor.
    Sram2Tcm,
}

/// The number of descriptors of each memory region controller that the plan uses. MRC0 holds 16, of
/// which the security engine reserves 13 to 15 (section 32.13.2).
pub const fn descriptors(controller: Controller) -> usize {
    if let Controller::Flash = controller {
        return 13;
    }
    16
}

/// The address ranges that each memory region controller protects on the S32K358 (section 19.1.2):
/// the start and the end, exclusive.
const SRAM01: (u32, u32) = (0x2040_0000, 0x2048_0000);
const SRAM2: (u32, u32) = (0x2048_0000, 0x204C_0000);
const TCM_BACKDOOR: (u32, u32) = (0x2100_0000, 0x2200_0000);
const PROGRAM_FLASH: (u32, u32) = (0x0040_0000, 0x00C0_0000);
const DATA_FLASH: (u32, u32) = (0x1000_0000, 0x1002_0000);

/// The granule of a memory region descriptor in bytes.
pub const GRANULE: u32 = 32;

/// One memory region descriptor: the controller, the start and the end address (inclusive, as the
/// hardware takes it), and the domain that it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// The memory region controller.
    pub controller: Controller,
    /// The first byte.
    pub start: u32,
    /// The last byte.
    pub end: u32,
    /// The domain that the descriptor gives read and write access.
    pub domain: Domain,
}

/// A DMA buffer of the manifest: its base, its size and the domain of its bus master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffer {
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
    /// The domain of the bus master that uses the buffer.
    pub domain: Domain,
}

/// Why the plan cannot hold the buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// A buffer is not on the granule of the descriptors, or has no size.
    NotAligned,
    /// A buffer is outside the memory that a controller protects, or crosses two controllers.
    OutsideMemory,
    /// A controller has no free descriptor for a buffer.
    NoDescriptor,
}

/// The largest number of descriptors in a plan: the descriptors of each controller.
pub const MAX_REGIONS: usize = 45;

/// The descriptors of a plan, in the order of the controllers, and the number in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The descriptors; the first `count` are in use.
    pub regions: [Region; MAX_REGIONS],
    /// The number of descriptors in use.
    pub count: usize,
}

const EMPTY: Region = Region {
    controller: Controller::Flash,
    start: 0,
    end: 0,
    domain: Domain::Cores,
};

/// Gives the controller that protects a span, or `None` when the span is outside the memory of each
/// controller or crosses two of them.
pub const fn controller_of(base: u32, size: u32) -> Option<Controller> {
    let Some(end) = base.checked_add(size) else {
        return None;
    };
    if base >= SRAM01.0 && end <= SRAM01.1 {
        return Some(Controller::Sram01);
    }
    let sram2 = base >= SRAM2.0 && end <= SRAM2.1;
    let tcm = base >= TCM_BACKDOOR.0 && end <= TCM_BACKDOOR.1;
    if sram2 || tcm {
        return Some(Controller::Sram2Tcm);
    }
    None
}

/// The descriptors of domain 0: each protected area, whole (SPH-CHIP-S32K3-012).
pub const CORE_AREAS: [Region; 5] = [
    core_area(Controller::Flash, PROGRAM_FLASH),
    core_area(Controller::Flash, DATA_FLASH),
    core_area(Controller::Sram01, SRAM01),
    core_area(Controller::Sram2Tcm, SRAM2),
    core_area(Controller::Sram2Tcm, TCM_BACKDOOR),
];

const fn core_area(controller: Controller, area: (u32, u32)) -> Region {
    Region {
        controller,
        start: area.0,
        end: area.1.wrapping_sub(1),
        domain: Domain::Cores,
    }
}

/// Counts the descriptors of a plan that a controller holds.
fn used(plan: &Plan, controller: Controller) -> usize {
    let mut count = 0_usize;
    for region in plan.regions.iter().take(plan.count) {
        if region.controller == controller {
            count = count.saturating_add(1);
        }
    }
    count
}

/// Adds a descriptor to a plan, or gives [`PlanError::NoDescriptor`] when its controller is full.
fn push(plan: &mut Plan, region: Region) -> Result<(), PlanError> {
    if used(plan, region.controller) >= descriptors(region.controller) {
        return Err(PlanError::NoDescriptor);
    }
    let Some(slot) = plan.regions.get_mut(plan.count) else {
        return Err(PlanError::NoDescriptor);
    };
    *slot = region;
    plan.count = plan.count.saturating_add(1);
    Ok(())
}

/// Gives the descriptor of a DMA buffer, or the reason that no descriptor can hold it.
fn buffer_region(buffer: &Buffer) -> Result<Region, PlanError> {
    let aligned = buffer.size > 0
        && buffer.base.is_multiple_of(GRANULE)
        && buffer.size.is_multiple_of(GRANULE);
    if !aligned {
        return Err(PlanError::NotAligned);
    }
    let Some(controller) = controller_of(buffer.base, buffer.size) else {
        return Err(PlanError::OutsideMemory);
    };
    Ok(Region {
        controller,
        start: buffer.base,
        end: buffer.base.saturating_add(buffer.size).saturating_sub(1),
        domain: buffer.domain,
    })
}

/// Gives the plan of the memory region descriptors: the areas of domain 0, then one descriptor for
/// each DMA buffer (SPH-CHIP-S32K3-012). A plan that does not fit stops the build when the kernel
/// evaluates it in a constant.
pub fn plan(buffers: &[Buffer]) -> Result<Plan, PlanError> {
    let mut plan = Plan {
        regions: [EMPTY; MAX_REGIONS],
        count: 0,
    };
    for region in CORE_AREAS {
        if let Err(error) = push(&mut plan, region) {
            return Err(error);
        }
    }
    for buffer in buffers {
        let region = buffer_region(buffer);
        let Ok(region) = region else {
            return Err(region.err().unwrap_or(PlanError::NoDescriptor));
        };
        if let Err(error) = push(&mut plan, region) {
            return Err(error);
        }
    }
    Ok(plan)
}

/// DdACP 011b: read and write for secure privileged and secure user accesses, none for nonsecure
/// (section 19.5.6.8, Table 91). The cores run secure, and a DMA master gets the secure attribute of
/// its domain assignment.
pub const ACP_SECURE_READ_WRITE: u32 = 0b011;
/// MRGD W3 and PDAC W1: VLD (bit 31) and LK2 = 11b (bits 30 and 29), valid and locked until reset.
pub const VALID_LOCKED: u32 = (1 << 31) | (0b11 << 29);
/// MDA DFMT1: VLD, LK1, DFMT = 1, SA = 00b (secure), PA = 01b (privileged).
const MDA_DFMT1_SECURE_PRIVILEGED: u32 = (1 << 31) | (1 << 30) | (1 << 29) | (0b01 << 4);
/// MDA DFMT0: VLD, LK1, DFMT = 0, PE = 00b, DIDS = 00b: the cores in the domain of the DID field.
const MDA_DFMT0_FIXED: u32 = (1 << 31) | (1 << 30);

/// Gives the access control word (MRGD W2 or PDAC W0) that gives domain `domain` read and write
/// access, and each other domain none.
pub const fn access_word(domain: Domain) -> u32 {
    ACP_SECURE_READ_WRITE << domain.id().saturating_mul(3)
}

/// Gives the words W0 to W3 of a memory region descriptor, with W3 valid and locked (section 19.8.3.17
/// to 19.8.3.20).
pub const fn region_words(region: &Region) -> [u32; 4] {
    [
        region.start & !(GRANULE - 1),
        region.end | (GRANULE - 1),
        access_word(region.domain),
        VALID_LOCKED,
    ]
}

/// Gives the master domain assignment word of a core initiator: domain `domain`, valid and locked
/// (section 19.8.3.13).
pub const fn core_assignment(domain: Domain) -> u32 {
    MDA_DFMT0_FIXED | domain.id()
}

/// Gives the master domain assignment word of a DMA initiator: domain `domain`, secure and privileged,
/// valid and locked (section 19.8.3.14).
pub const fn dma_assignment(domain: Domain) -> u32 {
    MDA_DFMT1_SECURE_PRIVILEGED | domain.id()
}

/// The bases of the peripheral bridges AIPS_0 to AIPS_2, each with 128 slots of 16 KiB (section 3.7).
const AIPS: [u32; 3] = [0x4000_0000, 0x4020_0000, 0x4040_0000];
/// The size of one peripheral slot.
const SLOT_BYTES: u32 = 0x4000;
/// The slots of one bridge.
const SLOTS_PER_AIPS: u32 = 128;

/// Gives the PDAC slot of the peripheral at `base`, or `None` for an address outside the bridges
/// (CSV of the peripheral memory map: slot = 128 times the bridge plus the 16 KiB slot in it).
pub const fn peripheral_slot(base: u32) -> Option<u32> {
    let mut index = 0_u32;
    let mut rest = AIPS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one bridge of `AIPS`.
    while let Some((bridge, tail)) = rest.split_first() {
        let Some(offset) = base.checked_sub(*bridge) else {
            return None;
        };
        let Some(slot) = offset.checked_div(SLOT_BYTES) else {
            return None;
        };
        if slot < SLOTS_PER_AIPS {
            return Some(index.saturating_mul(SLOTS_PER_AIPS).saturating_add(slot));
        }
        index = index.saturating_add(1);
        rest = tail;
    }
    None
}

/// The PDAC slots that the boot ROM configures and locks for the security engine, which the chip
/// layer does not write (sections 19.1.7.1 and 32.13.3 name different slots; the layer avoids each).
pub const BOOT_ROM_SLOTS: [u32; 4] = [155, 187, 188, 231];

/// Tells whether the chip layer may write the PDAC of slot `slot`.
pub const fn writable_slot(slot: u32) -> bool {
    let mut rest = BOOT_ROM_SLOTS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `BOOT_ROM_SLOTS`.
    while let Some((reserved, tail)) = rest.split_first() {
        if *reserved == slot {
            return false;
        }
        rest = tail;
    }
    true
}
