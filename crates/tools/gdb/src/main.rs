// @relation(SPH-DBG-040, SPH-DBG-042, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron debug proxy executable.
//!
//! `sophron-gdb <kernel-elf> <server-address> [listen-address]` connects to the gdb server of an
//! emulator or a debug probe, and serves a debugger on the listen address (default
//! `127.0.0.1:3334`). The proxy serves one debugger, and ends when the debugger disconnects.

use hs_sophron_gdb::elf::{read_kernel_elf, task_names};
use hs_sophron_gdb::layout::Layout;
use hs_sophron_gdb::proxy::{
    Action, Memory, Proxy, XPSR_REGNUM, resumes, rewrite_request, rewrite_supported_reply,
};
use hs_sophron_gdb::rsp::{INTERRUPT, Reader, Unit, frame, unhex};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

/// One peer: its stream and the bytes it sent that the proxy did not yet take.
struct Peer {
    stream: TcpStream,
    reader: Reader,
}

impl Peer {
    fn new(stream: TcpStream) -> std::io::Result<Peer> {
        stream.set_nodelay(true)?;
        Ok(Peer {
            stream,
            reader: Reader::default(),
        })
    }

    /// Gives the next unit, and waits at most `timeout` for it. `None` means: no unit yet.
    fn next(&mut self, timeout: Option<Duration>) -> std::io::Result<Option<Unit>> {
        loop {
            if let Some(unit) = self.reader.next_unit() {
                return self.acknowledge(unit).map(Some);
            }
            self.stream.set_read_timeout(timeout)?;
            let mut chunk = [0u8; 4096];
            let count = match self.stream.read(&mut chunk) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => count,
                Err(error) if is_timeout(&error) => return Ok(None),
                Err(error) => return Err(error),
            };
            self.reader.push(&chunk[..count]);
        }
    }

    /// Acknowledges a packet. The interrupt byte has no acknowledgement.
    fn acknowledge(&mut self, unit: Unit) -> std::io::Result<Unit> {
        if let Unit::Packet(_) = unit {
            self.stream.write_all(b"+")?;
        }
        Ok(unit)
    }

    /// Waits for the next packet, and drops an interrupt byte.
    fn packet(&mut self) -> std::io::Result<Vec<u8>> {
        loop {
            if let Some(Unit::Packet(payload)) = self.next(None)? {
                return Ok(payload);
            }
        }
    }

    fn send(&mut self, payload: &[u8]) -> std::io::Result<()> {
        self.stream.write_all(&frame(payload))
    }

    /// Sends a request and gives the reply.
    fn exchange(&mut self, payload: &[u8]) -> std::io::Result<Vec<u8>> {
        self.send(payload)?;
        self.packet()
    }
}

fn is_timeout(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

/// Reads target memory through the server below with `m` packets.
///
/// The QEMU gdb server reads memory with the memory protection of the current mode, so it refuses a
/// read of kernel memory while an unprivileged task runs. A debug probe reads through the debug
/// access port, past the memory protection unit. The proxy selects the physical memory mode of
/// QEMU for its own reads, and restores the virtual mode after each read. A server that does not
/// know the mode answers with an empty reply, and the read goes on in the mode that it has.
struct ServerMemory<'peer> {
    server: &'peer mut Peer,
}

impl ServerMemory<'_> {
    fn read_memory(&mut self, address: u32, length: u32) -> Option<Vec<u8>> {
        let reply = self
            .server
            .exchange(format!("m{address:x},{length:x}").as_bytes())
            .ok()?;
        if reply.first() == Some(&b'E') {
            return None;
        }
        unhex(&reply)
    }
}

impl Memory for ServerMemory<'_> {
    /// Reads xPSR of the core with a `p` packet of its register number.
    fn core_xpsr(&mut self) -> Option<u32> {
        let reply = self
            .server
            .exchange(format!("p{XPSR_REGNUM:x}").as_bytes())
            .ok()?;
        let bytes: [u8; 4] = unhex(&reply)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }

    /// Reads in the physical memory mode of QEMU, so that the memory protection unit of a halted
    /// task does not refuse the read. That mode reads only the Non-secure address space, so a read
    /// of Secure memory is then made in the mode of the core, which a halt in the kernel permits.
    fn read(&mut self, address: u32, length: u32) -> Option<Vec<u8>> {
        let physical = self.server.exchange(b"Qqemu.PhyMemMode:1").ok()? == b"OK";
        let bytes = self.read_memory(address, length);
        if physical {
            self.server.exchange(b"Qqemu.PhyMemMode:0").ok()?;
        }
        if bytes.is_none() && physical {
            return self.read_memory(address, length);
        }
        bytes
    }
}

/// Forwards a resume packet, and passes interrupts of the debugger to the server until the server
/// gives a stop reply.
fn resume(debugger: &mut Peer, server: &mut Peer, packet: &[u8]) -> std::io::Result<Vec<u8>> {
    server.send(&rewrite_request(packet))?;
    loop {
        if let Some(Unit::Packet(reply)) = server.next(Some(Duration::from_millis(20)))? {
            return Ok(reply);
        }
        if let Some(Unit::Interrupt) = debugger.next(Some(Duration::from_millis(1)))? {
            server.stream.write_all(&[INTERRUPT])?;
        }
    }
}

/// Serves one debugger until it disconnects.
fn serve(debugger: &mut Peer, server: &mut Peer, proxy: &mut Proxy) -> std::io::Result<()> {
    loop {
        let packet = debugger.packet()?;
        if resumes(&packet) {
            proxy.resumed();
            let reply = resume(debugger, server, &packet)?;
            proxy.stopped();
            debugger.send(&reply)?;
            continue;
        }
        let action = proxy.handle(
            &packet,
            &mut ServerMemory {
                server: &mut *server,
            },
        );
        let reply = match action {
            Action::Answer(reply) => reply,
            Action::Forward => {
                let reply = server.exchange(&rewrite_request(&packet))?;
                proxy.observe(&packet, &reply);
                reply
            }
        };
        let reply = if packet.starts_with(b"qSupported") {
            rewrite_supported_reply(&reply)
        } else {
            reply
        };
        debugger.send(&reply)?;
        if packet == b"D" || packet == b"k" {
            return Ok(());
        }
    }
}

/// Gives the task names of the image table and the kernel state layout of a kernel executable.
fn read_kernel(path: &str) -> Result<(Layout, Vec<String>), Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;
    let executable = read_kernel_elf(&bytes).map_err(|error| format!("{path}: {error}"))?;
    let names = task_names(&executable.table).map_err(|error| format!("{path}: {error}"))?;
    let layout = Layout::find(&executable.symbols, executable.flags)?;
    Ok((layout, names))
}

fn run(arguments: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let [kernel, server_address, rest @ ..] = arguments else {
        return Err("usage: sophron-gdb <kernel-elf> <server-address> [listen-address]".into());
    };
    let listen = rest.first().map_or("127.0.0.1:3334", String::as_str);
    let (layout, names) = read_kernel(kernel)?;
    let mut server = Peer::new(TcpStream::connect(server_address)?)?;
    let listener = TcpListener::bind(listen)?;
    eprintln!("sophron-gdb: {} tasks; debugger on {listen}", names.len());
    let (stream, _) = listener.accept()?;
    let mut debugger = Peer::new(stream)?;
    let mut proxy = Proxy::new(layout, names);
    match serve(&mut debugger, &mut server, &mut proxy) {
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(()),
        result => Ok(result?),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sophron-gdb: {error}");
            ExitCode::FAILURE
        }
    }
}
