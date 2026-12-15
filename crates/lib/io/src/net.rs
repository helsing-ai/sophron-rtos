// @relation(SPH-PORT-032, SPH-PORT-033, SPH-PORT-034, SPH-PORT-035, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! TCP sockets between QM tasks (SPH-PORT-033).
//!
//! A network driver task owns a stack that implements the `embedded-nal` [`TcpClientStack`], and
//! serves its operations as requests: [`NetServer`]. A client task holds no network device;
//! [`RemoteStack`] gives it the same trait through requests to the driver task (SPH-PORT-032).
//!
//! The driver does not wait for the network (SPH-PORT-035). An operation that cannot complete gives
//! [`nb::Error::WouldBlock`], and the driver posts the notification bit of the socket when the
//! socket can make progress. The trait has no readiness query, so the driver reads ahead into a
//! buffer of each socket to learn that received bytes are ready.

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use embedded_nal::{TcpClientStack, TcpError, TcpErrorKind, nb};
use hs_sophron_task::{Incoming, MAX_PAYLOAD, MAX_TASKS, SendOutcome, Sys, TaskId, TaskIndex};

/// Opens a socket. The payload is the notification bit; the reply is the socket handle.
pub const OP_SOCKET: u16 = 16;
/// Connects a socket. The payload is the handle and the remote address.
pub const OP_CONNECT: u16 = 17;
/// Sends bytes. The payload is the handle and the bytes; the reply is the count, two bytes.
pub const OP_SEND: u16 = 18;
/// Receives bytes. The payload is the handle and the capacity; the reply is the bytes.
pub const OP_RECEIVE: u16 = 19;
/// Closes a socket. The payload is the handle.
pub const OP_CLOSE: u16 = 20;

/// The operation is complete.
pub const CODE_DONE: u16 = 0;
/// The driver does not serve the operation code.
pub const CODE_UNKNOWN: u16 = 1;
/// The operation cannot complete now. The driver posts the bit of the socket on progress.
pub const CODE_WOULD_BLOCK: u16 = 2;
/// The socket does not belong to the caller (SPH-PORT-034).
pub const CODE_NOT_OWNER: u16 = 3;
/// The driver holds no free socket.
pub const CODE_NO_SOCKET: u16 = 4;
/// The payload is malformed.
pub const CODE_BAD_REQUEST: u16 = 5;
/// The connection is closed in the direction of the operation.
pub const CODE_PIPE_CLOSED: u16 = 6;
/// The stack reported a different error.
pub const CODE_STACK: u16 = 7;

/// The address family bytes of a remote address.
const FAMILY_V4: u8 = 4;
const FAMILY_V6: u8 = 6;
/// The size of the bytes count in a send reply.
const COUNT_BYTES: usize = 2;
/// The largest number of bytes that one send request carries, after the handle.
const MAX_SEND: usize = MAX_PAYLOAD - 1;

/// The error of a socket operation through a driver task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetError {
    /// The socket does not belong to the caller.
    NotOwner,
    /// The driver holds no free socket.
    NoSocket,
    /// The driver refused the request as malformed, or replied with a code that is not known.
    BadRequest,
    /// The connection is closed in the direction of the operation.
    PipeClosed,
    /// The stack of the driver reported a different error.
    Stack,
    /// The driver task faulted or restarted before it replied. Its sockets are gone.
    DriverFailed,
}

impl TcpError for NetError {
    fn kind(&self) -> TcpErrorKind {
        if *self == NetError::PipeClosed {
            return TcpErrorKind::PipeClosed;
        }
        TcpErrorKind::Other
    }
}

/// A socket of a client. Only the client instance that opened it may use it (SPH-PORT-034).
#[derive(Debug, PartialEq, Eq)]
pub struct Socket {
    handle: u8,
}

/// The client side: the `embedded-nal` TCP client trait through requests to a driver task.
pub struct RemoteStack<'sys, S: Sys> {
    sys: &'sys S,
    driver: TaskIndex,
    bit: u8,
}

impl<'sys, S: Sys> RemoteStack<'sys, S> {
    /// Creates a stack that sends to the driver task `driver`. The driver posts notification bit
    /// `bit` for each socket that this stack opens. The manifest shall permit the caller to send to
    /// the driver, and the driver to post to the caller.
    pub fn new(sys: &'sys S, driver: TaskIndex, bit: u8) -> RemoteStack<'sys, S> {
        RemoteStack { sys, driver, bit }
    }

    /// Gives the task interface, so that the client can wait for the notification bit.
    pub fn sys(&self) -> &'sys S {
        self.sys
    }

    /// Sends one request, and gives the length of the reply.
    fn request(
        &mut self,
        op: u16,
        payload: &[u8],
        reply: &mut [u8],
    ) -> nb::Result<usize, NetError> {
        let outcome = self.sys.send(self.driver, op, payload, reply);
        let SendOutcome::Replied { code, len } = outcome else {
            return Err(nb::Error::Other(NetError::DriverFailed));
        };
        result_of(code)?;
        Ok(len)
    }
}

/// Gives the result that a reply code stands for.
fn result_of(code: u16) -> nb::Result<(), NetError> {
    let error = match code {
        CODE_DONE => return Ok(()),
        CODE_WOULD_BLOCK => return Err(nb::Error::WouldBlock),
        CODE_NOT_OWNER => NetError::NotOwner,
        CODE_NO_SOCKET => NetError::NoSocket,
        CODE_PIPE_CLOSED => NetError::PipeClosed,
        CODE_STACK => NetError::Stack,
        _ => NetError::BadRequest,
    };
    Err(nb::Error::Other(error))
}

/// Gives the error of an operation that the trait declares as blocking-free.
fn complete<T>(result: nb::Result<T, NetError>) -> Result<T, NetError> {
    match result {
        Ok(value) => Ok(value),
        Err(nb::Error::Other(error)) => Err(error),
        Err(nb::Error::WouldBlock) => Err(NetError::BadRequest),
    }
}

impl<S: Sys> TcpClientStack for RemoteStack<'_, S> {
    type TcpSocket = Socket;
    type Error = NetError;

    fn socket(&mut self) -> Result<Socket, NetError> {
        let mut reply = [0u8; 1];
        let len = complete(self.request(OP_SOCKET, &[self.bit], &mut reply))?;
        if len != reply.len() {
            return Err(NetError::BadRequest);
        }
        Ok(Socket { handle: reply[0] })
    }

    fn connect(&mut self, socket: &mut Socket, remote: SocketAddr) -> nb::Result<(), NetError> {
        let mut payload = [0u8; 20];
        let len = encode_connect(socket.handle, remote, &mut payload);
        let request = payload.get(..len).unwrap_or(&[]);
        self.request(OP_CONNECT, request, &mut [])?;
        Ok(())
    }

    /// Sends at most 127 bytes in one request, and gives the number of bytes that the stack took.
    fn send(&mut self, socket: &mut Socket, buffer: &[u8]) -> nb::Result<usize, NetError> {
        let count = buffer.len().min(MAX_SEND);
        let mut payload = [0u8; MAX_PAYLOAD];
        payload[0] = socket.handle;
        let (body, source) = (payload.get_mut(1..=count), buffer.get(..count));
        let (Some(body), Some(source)) = (body, source) else {
            return Err(nb::Error::Other(NetError::BadRequest));
        };
        body.copy_from_slice(source);
        let mut reply = [0u8; COUNT_BYTES];
        let request = payload.get(..=count).unwrap_or(&[]);
        let len = self.request(OP_SEND, request, &mut reply)?;
        if len != COUNT_BYTES {
            return Err(nb::Error::Other(NetError::BadRequest));
        }
        Ok(usize::from(u16::from_le_bytes(reply)))
    }

    /// Receives at most 128 bytes in one request.
    fn receive(&mut self, socket: &mut Socket, buffer: &mut [u8]) -> nb::Result<usize, NetError> {
        let capacity = buffer.len().min(MAX_PAYLOAD);
        let capacity_byte = u8::try_from(capacity).unwrap_or(u8::MAX);
        let reply = buffer.get_mut(..capacity).unwrap_or(&mut []);
        self.request(OP_RECEIVE, &[socket.handle, capacity_byte], reply)
    }

    fn close(&mut self, socket: Socket) -> Result<(), NetError> {
        complete(self.request(OP_CLOSE, &[socket.handle], &mut []))?;
        Ok(())
    }
}

/// Writes a connect payload: the handle, the family, the port and the address. Gives its length.
fn encode_connect(handle: u8, remote: SocketAddr, out: &mut [u8; 20]) -> usize {
    let [port_low, port_high] = remote.port().to_le_bytes();
    let (family, octets, len): (u8, [u8; 16], usize) = match remote.ip() {
        IpAddr::V4(address) => {
            let mut octets = [0u8; 16];
            octets[..4].copy_from_slice(&address.octets());
            (FAMILY_V4, octets, 4)
        }
        IpAddr::V6(address) => (FAMILY_V6, address.octets(), 16),
    };
    out[..4].copy_from_slice(&[handle, family, port_low, port_high]);
    out[4..].copy_from_slice(&octets);
    4 + len
}

/// Reads the remote address of a connect payload, after the handle.
fn decode_address(bytes: &[u8]) -> Option<SocketAddr> {
    let (&family, rest) = bytes.split_first()?;
    let (port, address) = rest.split_at_checked(2)?;
    let port = u16::from_le_bytes(port.try_into().ok()?);
    let ip = match family {
        FAMILY_V4 => IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(address).ok()?)),
        FAMILY_V6 => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(address).ok()?)),
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// What a client waits for after a reply that would block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Nothing,
    Connect(SocketAddr),
    Receive,
    Send,
}

/// A socket of the driver, with its owner and the bytes that the driver read ahead.
struct Slot<K> {
    socket: K,
    owner: TaskId,
    bit: u8,
    wait: Wait,
    ahead: [u8; MAX_PAYLOAD],
    ahead_len: usize,
    failure: Option<u16>,
}

/// The driver side: serves the operations of a [`TcpClientStack`] to client tasks, with at most
/// `N` open sockets.
pub struct NetServer<T: TcpClientStack, const N: usize> {
    stack: T,
    slots: [Option<Slot<T::TcpSocket>>; N],
    generations: [Option<u16>; MAX_TASKS],
}

/// Gives the reply code of a stack error.
fn code_of<E: TcpError>(error: &E) -> u16 {
    if error.kind() == TcpErrorKind::PipeClosed {
        return CODE_PIPE_CLOSED;
    }
    CODE_STACK
}

impl<T: TcpClientStack, const N: usize> NetServer<T, N> {
    /// Creates a server that owns `stack`.
    pub fn new(stack: T) -> NetServer<T, N> {
        NetServer {
            stack,
            slots: [const { None }; N],
            generations: [None; MAX_TASKS],
        }
    }

    /// Gives the stack, so that the driver can poll it.
    pub fn stack_mut(&mut self) -> &mut T {
        &mut self.stack
    }

    /// Serves one request, and replies to it.
    pub fn handle<S: Sys>(&mut self, sys: &S, request: &Incoming) {
        self.retire_earlier(request.sender);
        let bytes = request.payload.as_slice().unwrap_or(&[]);
        let mut reply = [0u8; MAX_PAYLOAD];
        let (code, len) = match request.op {
            OP_SOCKET => self.open(request.sender, bytes, &mut reply),
            OP_CONNECT => (self.connect(request.sender, bytes), 0),
            OP_SEND => self.send(request.sender, bytes, &mut reply),
            OP_RECEIVE => self.receive(request.sender, bytes, &mut reply),
            OP_CLOSE => (self.close(request.sender, bytes), 0),
            _ => (CODE_UNKNOWN, 0),
        };
        let _ = sys.reply(request.sender, code, reply.get(..len).unwrap_or(&[]));
    }

    /// Advances each socket whose client waits, and posts the bit of each socket that made
    /// progress (SPH-PORT-035). The driver calls this after it polls the stack.
    pub fn service<S: Sys>(&mut self, sys: &S) {
        let stack = &mut self.stack;
        for slot in self.slots.iter_mut().flatten() {
            if slot.wait == Wait::Nothing || !advance(stack, slot) {
                continue;
            }
            slot.wait = Wait::Nothing;
            sys.post(slot.owner.index, 1u32 << slot.bit);
        }
    }

    /// Closes each socket of an earlier instance of the sender (SPH-PORT-034).
    fn retire_earlier(&mut self, sender: TaskId) {
        let Some(known) = self.generations.get_mut(sender.index.as_usize()) else {
            return;
        };
        let same = *known == Some(sender.generation);
        *known = Some(sender.generation);
        if same {
            return;
        }
        for entry in &mut self.slots {
            let earlier = matches!(entry, Some(slot) if slot.owner.index == sender.index && slot.owner != sender);
            if !earlier {
                continue;
            }
            if let Some(slot) = entry.take() {
                let _ = self.stack.close(slot.socket);
            }
        }
    }

    /// Gives the slot index of the socket that the payload names, when the sender owns it.
    fn owned(&self, sender: TaskId, bytes: &[u8]) -> Result<usize, u16> {
        let Some(&handle) = bytes.first() else {
            return Err(CODE_BAD_REQUEST);
        };
        let index = usize::from(handle);
        let owner = self
            .slots
            .get(index)
            .and_then(Option::as_ref)
            .map(|slot| slot.owner);
        if owner != Some(sender) {
            return Err(CODE_NOT_OWNER);
        }
        Ok(index)
    }

    fn open(&mut self, sender: TaskId, bytes: &[u8], reply: &mut [u8]) -> (u16, usize) {
        let Some(&bit) = bytes.first() else {
            return (CODE_BAD_REQUEST, 0);
        };
        if bit >= 32 {
            return (CODE_BAD_REQUEST, 0);
        }
        let Some(index) = self.slots.iter().position(Option::is_none) else {
            return (CODE_NO_SOCKET, 0);
        };
        let (Ok(handle), Some(entry)) = (u8::try_from(index), self.slots.get_mut(index)) else {
            return (CODE_NO_SOCKET, 0);
        };
        let socket = match self.stack.socket() {
            Ok(socket) => socket,
            Err(error) => return (code_of(&error), 0),
        };
        *entry = Some(Slot {
            socket,
            owner: sender,
            bit,
            wait: Wait::Nothing,
            ahead: [0; MAX_PAYLOAD],
            ahead_len: 0,
            failure: None,
        });
        reply[0] = handle;
        (CODE_DONE, 1)
    }

    fn connect(&mut self, sender: TaskId, bytes: &[u8]) -> u16 {
        let index = match self.owned(sender, bytes) {
            Ok(index) => index,
            Err(code) => return code,
        };
        let Some(remote) = bytes.get(1..).and_then(decode_address) else {
            return CODE_BAD_REQUEST;
        };
        let Some(Some(slot)) = self.slots.get_mut(index) else {
            return CODE_NOT_OWNER;
        };
        match self.stack.connect(&mut slot.socket, remote) {
            Ok(()) => CODE_DONE,
            Err(nb::Error::WouldBlock) => {
                slot.wait = Wait::Connect(remote);
                CODE_WOULD_BLOCK
            }
            Err(nb::Error::Other(error)) => code_of(&error),
        }
    }

    fn send(&mut self, sender: TaskId, bytes: &[u8], reply: &mut [u8]) -> (u16, usize) {
        let index = match self.owned(sender, bytes) {
            Ok(index) => index,
            Err(code) => return (code, 0),
        };
        let Some(Some(slot)) = self.slots.get_mut(index) else {
            return (CODE_NOT_OWNER, 0);
        };
        let data = bytes.get(1..).unwrap_or(&[]);
        match self.stack.send(&mut slot.socket, data) {
            Ok(count) => {
                let count = u16::try_from(count).unwrap_or(u16::MAX).to_le_bytes();
                reply[..COUNT_BYTES].copy_from_slice(&count);
                (CODE_DONE, COUNT_BYTES)
            }
            Err(nb::Error::WouldBlock) => {
                slot.wait = Wait::Send;
                (CODE_WOULD_BLOCK, 0)
            }
            Err(nb::Error::Other(error)) => (code_of(&error), 0),
        }
    }

    fn receive(&mut self, sender: TaskId, bytes: &[u8], reply: &mut [u8]) -> (u16, usize) {
        let index = match self.owned(sender, bytes) {
            Ok(index) => index,
            Err(code) => return (code, 0),
        };
        let capacity = bytes
            .get(1)
            .map_or(0, |&byte| usize::from(byte))
            .min(reply.len());
        let Some(Some(slot)) = self.slots.get_mut(index) else {
            return (CODE_NOT_OWNER, 0);
        };
        let out = reply.get_mut(..capacity).unwrap_or(&mut []);
        if slot.ahead_len > 0 {
            return (CODE_DONE, take_ahead(slot, out));
        }
        if let Some(code) = slot.failure.take() {
            return (code, 0);
        }
        match self.stack.receive(&mut slot.socket, out) {
            Ok(count) if count > 0 => (CODE_DONE, count),
            Ok(_) | Err(nb::Error::WouldBlock) => {
                slot.wait = Wait::Receive;
                (CODE_WOULD_BLOCK, 0)
            }
            Err(nb::Error::Other(error)) => (code_of(&error), 0),
        }
    }

    fn close(&mut self, sender: TaskId, bytes: &[u8]) -> u16 {
        let index = match self.owned(sender, bytes) {
            Ok(index) => index,
            Err(code) => return code,
        };
        let Some(slot) = self.slots.get_mut(index).and_then(Option::take) else {
            return CODE_NOT_OWNER;
        };
        match self.stack.close(slot.socket) {
            Ok(()) => CODE_DONE,
            Err(error) => code_of(&error),
        }
    }
}

/// Moves the bytes that the driver read ahead into `out`, and gives their number.
fn take_ahead<K>(slot: &mut Slot<K>, out: &mut [u8]) -> usize {
    let count = slot.ahead_len.min(out.len());
    let (Some(target), Some(source)) = (out.get_mut(..count), slot.ahead.get(..count)) else {
        return 0;
    };
    target.copy_from_slice(source);
    slot.ahead.copy_within(count..slot.ahead_len, 0);
    slot.ahead_len -= count;
    count
}

/// Tries the operation that the client of `slot` waits for. Gives true when the client can make
/// progress.
fn advance<T: TcpClientStack>(stack: &mut T, slot: &mut Slot<T::TcpSocket>) -> bool {
    match slot.wait {
        Wait::Nothing => false,
        // The trait has no query for free transmit space, so a client that would block on a send
        // tries again after the next poll of the stack.
        Wait::Send => true,
        Wait::Connect(remote) => !matches!(
            stack.connect(&mut slot.socket, remote),
            Err(nb::Error::WouldBlock)
        ),
        Wait::Receive => read_ahead(stack, slot),
    }
}

/// Reads received bytes into the buffer of `slot`. Gives true when bytes or an error arrived.
fn read_ahead<T: TcpClientStack>(stack: &mut T, slot: &mut Slot<T::TcpSocket>) -> bool {
    match stack.receive(&mut slot.socket, &mut slot.ahead) {
        Ok(count) => {
            slot.ahead_len = count;
            count > 0
        }
        Err(nb::Error::WouldBlock) => false,
        Err(nb::Error::Other(error)) => {
            slot.failure = Some(code_of(&error));
            true
        }
    }
}
