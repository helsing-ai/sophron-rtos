// @relation(SPH-DBG-032, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The layout of the kernel state that the proxy reads (SPH-DBG-032).
//!
//! The proxy reads two values of the architecture layer: the saved context of each task and of the
//! idle context, and the pointer to the current context. The path of the symbols gives the
//! instruction set of the layer, and the floating-point ABI in the ELF header gives its variant.
//! The trap entry of each layer fixes the C layout of its saved context, and this module repeats
//! it. The proxy refuses a kernel executable of a layer whose layout it does not hold, or with a
//! symbol whose size differs from the size of the layout, so that it does not show a wrong state.

use crate::elf::{Symbol, float_abi_of};

/// The number of task slots of the architecture layer.
pub const MAX_TASKS: u32 = 32;

/// The architecture layer of a kernel executable (SPH-PORT-025). The symbol path gives the
/// instruction set, and the floating-point ABI in the ELF header gives the variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    /// ARMv7-M, soft float.
    Armv7m,
    /// ARMv7E-M, hard float: a context holds r4 to r11, psp, control, exc_return and s16 to s31.
    Armv7mHf,
    /// ARMv8-M Mainline, soft float: a context holds r4 to r11, psp, control, the process stack
    /// limit and exc_return.
    Armv8m,
    /// ARMv8-M Mainline, hard float: the context of `Armv8m`, then s16 to s31.
    Armv8mHf,
}

impl Arch {
    /// Gives the name of the architecture layer, as a board declaration states it.
    pub const fn name(self) -> &'static str {
        match self {
            Arch::Armv7m => "armv7m",
            Arch::Armv7mHf => "armv7m-hf",
            Arch::Armv8m => "armv8m",
            Arch::Armv8mHf => "armv8m-hf",
        }
    }

    /// Gives the size of one saved context, or `None` for a layer whose layout the proxy does not
    /// hold.
    pub const fn context_bytes(self) -> Option<u64> {
        match self {
            Arch::Armv7mHf => Some(4 * (8 + 3 + 16)),
            Arch::Armv8m => Some(4 * (8 + 4)),
            Arch::Armv8mHf => Some(4 * (8 + 4 + 16)),
            Arch::Armv7m => None,
        }
    }
}

/// The instruction sets that the proxy knows: the path of the context table symbol and of the
/// current context symbol before the Rust symbol hash, and the layer of each floating-point ABI.
const INSTRUCTION_SETS: [(&str, &str, Arch, Arch); 2] = [
    (
        "hs_sophron_arch_armv7m6target8CONTEXTS",
        "hs_sophron_arch_armv7m6target7CURRENT",
        Arch::Armv7m,
        Arch::Armv7mHf,
    ),
    (
        "hs_sophron_arch_armv8m6target8CONTEXTS",
        "hs_sophron_arch_armv8m6target7CURRENT",
        Arch::Armv8m,
        Arch::Armv8mHf,
    ),
];

/// A kernel executable that the proxy refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// The executable holds no symbol of this name.
    Missing(&'static str),
    /// The symbol of this name has a size that the layout does not give.
    Size(&'static str),
    /// The address of the symbol is not a 32-bit address.
    Address(&'static str),
    /// The ELF header states no floating-point ABI.
    FloatAbi,
    /// The proxy holds no context layout for this architecture layer.
    Unsupported(&'static str),
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::Missing(name) => {
                write!(formatter, "the kernel executable has no symbol {name}")
            }
            LayoutError::Size(name) => write!(
                formatter,
                "the symbol {name} has a size that the proxy does not know; the layout changed"
            ),
            LayoutError::Address(name) => {
                write!(formatter, "the symbol {name} has no 32-bit address")
            }
            LayoutError::FloatAbi => {
                write!(formatter, "the ELF header states no floating-point ABI")
            }
            LayoutError::Unsupported(layer) => write!(
                formatter,
                "the proxy holds no context layout for architecture layer {layer}"
            ),
        }
    }
}

impl std::error::Error for LayoutError {}

/// The addresses of the kernel state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The architecture layer.
    pub arch: Arch,
    /// The size of one saved context.
    pub context_bytes: u32,
    /// The address of the context table.
    pub contexts: u32,
    /// The address of the pointer to the current context.
    pub current: u32,
}

/// Gives the address of the symbol whose mangled name holds `path`, after a check of its size.
fn find_symbol(
    symbols: &[Symbol],
    path: &str,
    name: &'static str,
    size: u64,
) -> Result<u32, LayoutError> {
    let symbol = symbols
        .iter()
        .find(|symbol| symbol.name.contains(path))
        .ok_or(LayoutError::Missing(name))?;
    if symbol.size != size {
        return Err(LayoutError::Size(name));
    }
    u32::try_from(symbol.address).map_err(|_| LayoutError::Address(name))
}

impl Layout {
    /// Finds the kernel state in the symbols of a kernel executable, with the processor flags of
    /// its ELF header.
    ///
    /// # Errors
    ///
    /// Refuses an executable without the symbols, with a symbol of a different size, without a
    /// floating-point ABI, or of a layer whose layout the proxy does not hold.
    pub fn find(symbols: &[Symbol], flags: u32) -> Result<Layout, LayoutError> {
        let (contexts_path, current_path, soft, hard) = INSTRUCTION_SETS
            .into_iter()
            .find(|set| symbols.iter().any(|symbol| symbol.name.contains(set.0)))
            .ok_or(LayoutError::Missing("CONTEXTS"))?;
        let arch = match float_abi_of(flags) {
            Some("soft") => soft,
            Some("hard") => hard,
            _ => return Err(LayoutError::FloatAbi),
        };
        let context_bytes = arch
            .context_bytes()
            .ok_or(LayoutError::Unsupported(arch.name()))?;
        let table_bytes = context_bytes * (u64::from(MAX_TASKS) + 1);
        Ok(Layout {
            arch,
            context_bytes: u32::try_from(context_bytes).unwrap_or(u32::MAX),
            contexts: find_symbol(symbols, contexts_path, "CONTEXTS", table_bytes)?,
            current: find_symbol(symbols, current_path, "CURRENT", 4)?,
        })
    }

    /// Gives the address of the saved context of slot `index`.
    pub fn context_address(&self, index: u32) -> u32 {
        let offset = self.context_bytes.saturating_mul(index);
        self.contexts.saturating_add(offset)
    }

    /// Gives the slot index of the idle context.
    pub fn idle_index(&self) -> u32 {
        MAX_TASKS
    }

    /// Gives the slot index of a context address, or `None` for an address outside the table.
    pub fn index_of(&self, address: u32) -> Option<u32> {
        let offset = address.checked_sub(self.contexts)?;
        let size = self.context_bytes;
        let index = offset.checked_div(size)?;
        let aligned = offset.checked_rem(size)? == 0;
        (aligned && index <= MAX_TASKS).then_some(index)
    }
}

/// A saved context, as the trap entry stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedContext {
    /// Registers r4 to r11.
    pub r4_r11: [u32; 8],
    /// The process stack pointer of the task.
    pub psp: u32,
    /// The CONTROL value of thread mode.
    pub control: u32,
    /// The EXC_RETURN value that resumes the task.
    pub exc_return: u32,
    /// Registers s16 to s31, valid when bit 4 of `exc_return` is zero.
    pub s16_s31: [u32; 16],
}

impl SavedContext {
    /// Decodes a saved context of `arch` from its little-endian bytes, or gives `None` for a short
    /// slice or a layer whose layout the proxy does not hold. An ARMv8-M context holds the process
    /// stack limit before exc_return, and an `armv8m-hf` context holds s16 to s31 after it.
    pub fn decode(arch: Arch, bytes: &[u8]) -> Option<SavedContext> {
        let length = usize::try_from(arch.context_bytes()?).ok()?;
        let words = words(bytes.get(..length)?);
        let mut r4_r11 = [0u32; 8];
        r4_r11.copy_from_slice(words.get(..8)?);
        let mut s16_s31 = [0u32; 16];
        let exc_return_at = match arch {
            Arch::Armv7mHf => {
                s16_s31.copy_from_slice(words.get(11..27)?);
                10
            }
            Arch::Armv8m => 11,
            Arch::Armv8mHf => {
                s16_s31.copy_from_slice(words.get(12..28)?);
                11
            }
            Arch::Armv7m => return None,
        };
        Some(SavedContext {
            r4_r11,
            psp: *words.get(8)?,
            control: *words.get(9)?,
            exc_return: *words.get(exc_return_at)?,
            s16_s31,
        })
    }

    /// Tells whether the exception frame of the task holds floating-point state.
    pub fn has_fp_frame(&self) -> bool {
        self.exc_return & (1 << 4) == 0
    }
}

/// Gives the little-endian words of `bytes`. A trailing part of a word is ignored.
pub fn words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}
