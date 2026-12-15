// @relation(SPH-HOST-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A TCP stack for the host port on the sockets of the host operating system (SPH-HOST-011).
//!
//! Each socket is non-blocking. A connect that is in progress, and a send or a receive that cannot
//! complete, give `nb::Error::WouldBlock`. The network driver task of a host system serves this
//! stack to its clients (SPH-PORT-033), as a driver task on a target serves smoltcp.

use embedded_nal::{TcpClientStack, TcpError, TcpErrorKind, nb};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::io::{ErrorKind, Read, Write};
use std::net::SocketAddr;

/// A socket of the host stack. It has an operating system socket after the first connect.
#[derive(Debug, Default)]
pub struct HostTcpSocket {
    socket: Option<Socket>,
    connected: bool,
}

/// The error of the host stack.
#[derive(Debug)]
pub struct HostTcpError {
    kind: TcpErrorKind,
    /// The error of the host operating system, for a diagnostic.
    pub source: std::io::Error,
}

impl TcpError for HostTcpError {
    fn kind(&self) -> TcpErrorKind {
        self.kind
    }
}

/// Gives the stack error of an operating system error.
fn stack_error(source: std::io::Error) -> HostTcpError {
    let closed = matches!(
        source.kind(),
        ErrorKind::BrokenPipe
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::UnexpectedEof
    );
    let kind = if closed {
        TcpErrorKind::PipeClosed
    } else {
        TcpErrorKind::Other
    };
    HostTcpError { kind, source }
}

/// Gives the non-blocking result of an operating system error.
fn nb_error(source: std::io::Error) -> nb::Error<HostTcpError> {
    if source.kind() == ErrorKind::WouldBlock {
        return nb::Error::WouldBlock;
    }
    nb::Error::Other(stack_error(source))
}

/// The TCP stack of the host port.
#[derive(Debug, Default)]
pub struct HostTcpStack;

impl HostTcpStack {
    /// Creates the stack.
    pub fn new() -> HostTcpStack {
        HostTcpStack
    }
}

/// Starts a non-blocking connect to `remote` on a new socket.
fn start_connect(remote: SocketAddr) -> nb::Result<Socket, HostTcpError> {
    let socket = Socket::new(
        Domain::for_address(remote),
        Type::STREAM,
        Some(Protocol::TCP),
    )
    .map_err(|error| nb::Error::Other(stack_error(error)))?;
    socket
        .set_nonblocking(true)
        .map_err(|error| nb::Error::Other(stack_error(error)))?;
    let _ = socket.set_tcp_nodelay(true);
    let started = socket.connect(&SockAddr::from(remote));
    let in_progress =
        matches!(&started, Err(error) if error.raw_os_error() == Some(libc::EINPROGRESS));
    if let (Err(error), false) = (started, in_progress) {
        return Err(nb::Error::Other(stack_error(error)));
    }
    Ok(socket)
}

/// Gives the state of a connect in progress: complete, failed, or still in progress.
fn poll_connect(socket: &Socket) -> nb::Result<(), HostTcpError> {
    match socket.take_error() {
        Ok(Some(error)) | Err(error) => return Err(nb::Error::Other(stack_error(error))),
        Ok(None) => {}
    }
    if socket.peer_addr().is_ok() {
        return Ok(());
    }
    Err(nb::Error::WouldBlock)
}

/// Gives the operating system socket of a connected socket.
fn connected(socket: &mut HostTcpSocket) -> nb::Result<&mut Socket, HostTcpError> {
    let not_connected =
        || nb::Error::Other(stack_error(std::io::Error::from(ErrorKind::NotConnected)));
    if !socket.connected {
        return Err(not_connected());
    }
    socket.socket.as_mut().ok_or_else(not_connected)
}

impl TcpClientStack for HostTcpStack {
    type TcpSocket = HostTcpSocket;
    type Error = HostTcpError;

    fn socket(&mut self) -> Result<HostTcpSocket, HostTcpError> {
        Ok(HostTcpSocket::default())
    }

    fn connect(
        &mut self,
        socket: &mut HostTcpSocket,
        remote: SocketAddr,
    ) -> nb::Result<(), HostTcpError> {
        if socket.connected {
            return Ok(());
        }
        let os_socket = match socket.socket.take() {
            Some(os_socket) => os_socket,
            None => start_connect(remote)?,
        };
        let state = poll_connect(&os_socket);
        let pending = matches!(state, Err(nb::Error::WouldBlock));
        socket.connected = state.is_ok();
        if socket.connected || pending {
            socket.socket = Some(os_socket);
        }
        state
    }

    fn send(
        &mut self,
        socket: &mut HostTcpSocket,
        buffer: &[u8],
    ) -> nb::Result<usize, HostTcpError> {
        connected(socket)?.write(buffer).map_err(nb_error)
    }

    fn receive(
        &mut self,
        socket: &mut HostTcpSocket,
        buffer: &mut [u8],
    ) -> nb::Result<usize, HostTcpError> {
        let count = connected(socket)?.read(buffer).map_err(nb_error)?;
        let peer_closed = count == 0 && !buffer.is_empty();
        if peer_closed {
            return Err(nb::Error::Other(stack_error(std::io::Error::from(
                ErrorKind::UnexpectedEof,
            ))));
        }
        Ok(count)
    }

    fn close(&mut self, socket: HostTcpSocket) -> Result<(), HostTcpError> {
        drop(socket);
        Ok(())
    }
}
