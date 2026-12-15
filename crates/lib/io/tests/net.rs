// @relation(SPH-PORT-032, SPH-PORT-033, SPH-PORT-034, SPH-PORT-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of a client that uses TCP sockets through a network driver task, on the host port with the
//! real kernel. The driver task serves an in-memory stack, so the tests reach no network.
#![allow(
    clippy::unwrap_used,
    clippy::unwrap_in_result,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use embedded_nal::{TcpClientStack, TcpError, TcpErrorKind, nb};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_io::net::{NetError, NetServer, RemoteStack, Socket};
use hs_sophron_supervisor::{Policy, RestartPolicy, Window};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{MAX_TASKS, Received, Start, Sys, TaskIndex, Timer};
use std::collections::VecDeque;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::time::Duration;

const DRIVER: TaskIndex = TaskIndex(1);
/// The notification bit of the driver timer.
const TICK_US: u64 = 1_000;
/// The notification bit that each client names for its sockets.
const NET_BIT: u8 = 3;
/// The number of driver services that a connection takes to complete.
const CONNECT_SERVICES: u32 = 3;

/// One socket of the in-memory stack.
#[derive(Debug, Default)]
struct FakeSocket {
    remote: Option<SocketAddr>,
    services_to_connect: u32,
    connected: bool,
    receive: VecDeque<u8>,
    sent: Vec<u8>,
    peer_closed: bool,
    closed: bool,
    /// Set when a receive found no data, so that the peer answers only after the client waited.
    receive_waited: bool,
}

/// The state of the in-memory stack, kept outside the driver task so that a test can read it and
/// script the peer.
static SOCKETS: Mutex<Vec<FakeSocket>> = Mutex::new(Vec::new());

/// A stack whose connections complete after [`CONNECT_SERVICES`] driver services, and whose peer
/// is a test.
struct FakeStack;

impl FakeStack {
    /// Advances each pending connection by one service.
    fn service(&mut self) {
        for socket in SOCKETS.lock().unwrap().iter_mut() {
            if socket.remote.is_some() && !socket.connected {
                socket.services_to_connect = socket.services_to_connect.saturating_sub(1);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FakeError {
    PeerClosed,
}

impl TcpError for FakeError {
    fn kind(&self) -> TcpErrorKind {
        TcpErrorKind::PipeClosed
    }
}

impl TcpClientStack for FakeStack {
    type TcpSocket = usize;
    type Error = FakeError;

    fn socket(&mut self) -> Result<usize, FakeError> {
        let mut sockets = SOCKETS.lock().unwrap();
        sockets.push(FakeSocket {
            services_to_connect: CONNECT_SERVICES,
            ..FakeSocket::default()
        });
        Ok(sockets.len() - 1)
    }

    fn connect(&mut self, socket: &mut usize, remote: SocketAddr) -> nb::Result<(), FakeError> {
        let mut sockets = SOCKETS.lock().unwrap();
        let socket = &mut sockets[*socket];
        socket.remote = Some(remote);
        if socket.services_to_connect > 0 {
            return Err(nb::Error::WouldBlock);
        }
        socket.connected = true;
        Ok(())
    }

    fn send(&mut self, socket: &mut usize, buffer: &[u8]) -> nb::Result<usize, FakeError> {
        let mut sockets = SOCKETS.lock().unwrap();
        sockets[*socket].sent.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn receive(&mut self, socket: &mut usize, buffer: &mut [u8]) -> nb::Result<usize, FakeError> {
        let mut sockets = SOCKETS.lock().unwrap();
        let socket = &mut sockets[*socket];
        if socket.receive.is_empty() && socket.peer_closed {
            return Err(nb::Error::Other(FakeError::PeerClosed));
        }
        if socket.receive.is_empty() {
            socket.receive_waited = true;
            return Err(nb::Error::WouldBlock);
        }
        let mut count = 0;
        for slot in buffer.iter_mut() {
            let Some(byte) = socket.receive.pop_front() else {
                break;
            };
            *slot = byte;
            count += 1;
        }
        Ok(count)
    }

    fn close(&mut self, socket: usize) -> Result<(), FakeError> {
        SOCKETS.lock().unwrap()[socket].closed = true;
        Ok(())
    }
}

/// The budget, the period budget and the period of each task, in microseconds: the limit of a run.
/// The port charges a stall of the host to the task that runs (SPH-HOST-004), so a short budget lets
/// a loaded host fault a task before it has its result. These tests do not test a budget.
const TASK_BUDGET_US: u32 = 10_000_000;

fn entry(
    band: Band,
    priority: u8,
    send_mask: hs_sophron_task::TaskMask,
    post_mask: hs_sophron_task::TaskMask,
    restart_times: u8,
) -> TaskEntry {
    TaskEntry {
        name: [0; 16],
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times,
        restart_window_s: 0,
        budget_us: TASK_BUDGET_US,
        stack_bytes: 64 * 1024,
        send_mask,
        post_mask,
        period_us: TASK_BUDGET_US,
        period_budget_us: TASK_BUDGET_US,
        grants: 0,
    }
}

/// The supervisor, the driver task, and two clients that may send to the driver. The driver may
/// post to both clients, and the first client may restart once.
fn table() -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: 1 << 31,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let tasks = [
        entry(Band::Safety, 0, 0, 0, 0),
        entry(Band::Qm, 1, 0, 0b1100, 0),
        entry(Band::Qm, 2, 1 << 1, 0, 1),
        entry(Band::Qm, 3, 1 << 1, 0, 0),
    ];
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

fn supervisor(sys: &HostSys, _start: Start) {
    let mut restarts = [RestartPolicy::NEVER; MAX_TASKS];
    restarts[2] = RestartPolicy {
        times: 1,
        window: Window::Unbounded,
    };
    let policy = Policy {
        fault_bits: 1 << 31,
        task_count: 4,
        restarts,
    };
    // The timer handle, as the start code creates it, on bit 0 (SPH-PORT-013).
    let timer = Timer::from_start_code(sys.clone(), 1);
    hs_sophron_supervisor::run(sys, timer, &policy);
}

/// The driver task: it serves requests, and services the stack on each timer tick.
fn driver(sys: &HostSys, _start: Start) {
    // The timer handle, as the start code creates it, on bit 0 (SPH-PORT-013).
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    let mut server: NetServer<FakeStack, 4> = NetServer::new(FakeStack);
    let mut deadline = sys.now_us();
    loop {
        deadline += TICK_US;
        timer.arm(deadline);
        loop {
            let received = sys.recv(timer.bit(), true);
            let Received::Request(request) = received else {
                break;
            };
            server.handle(sys, &request);
        }
        server.stack_mut().service();
        server.service(sys);
    }
}

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

/// Waits for the socket notification bit only. A client that holds no timer can make progress
/// only when the driver posts to it.
fn wait_for_network(stack: &mut RemoteStack<'_, HostSys>) {
    stack.sys().recv(1 << NET_BIT, false);
}

/// What the client of the exchange test observed.
#[derive(Clone, Debug, Default, PartialEq)]
struct Exchange {
    connect_calls: u32,
    connect_would_block: bool,
    received: Vec<u8>,
    receive_would_block: bool,
    peer_closed: Option<TcpErrorKind>,
}

static EXCHANGE: Mutex<Option<Exchange>> = Mutex::new(None);

fn exchange_client(sys: &HostSys, _start: Start) {
    let mut observed = Exchange::default();
    {
        let mut stack = RemoteStack::new(sys, DRIVER, NET_BIT);
        let mut socket = stack.socket().expect("a free socket");
        let remote = SocketAddr::from((Ipv4Addr::new(192, 0, 2, 7), 4222));
        loop {
            observed.connect_calls += 1;
            match stack.connect(&mut socket, remote) {
                Ok(()) => break,
                Err(nb::Error::WouldBlock) => observed.connect_would_block = true,
                Err(nb::Error::Other(error)) => panic!("connect failed: {error:?}"),
            }
            wait_for_network(&mut stack);
        }
        let sent = stack.send(&mut socket, b"PING\r\n").expect("send");
        assert_eq!(sent, 6);
        let mut buffer = [0u8; 64];
        loop {
            match stack.receive(&mut socket, &mut buffer) {
                Ok(count) => {
                    observed.received.extend_from_slice(&buffer[..count]);
                    break;
                }
                Err(nb::Error::WouldBlock) => observed.receive_would_block = true,
                Err(nb::Error::Other(error)) => panic!("receive failed: {error:?}"),
            }
            wait_for_network(&mut stack);
        }
        loop {
            match stack.receive(&mut socket, &mut buffer) {
                Ok(_) => {}
                Err(nb::Error::WouldBlock) => wait_for_network(&mut stack),
                Err(nb::Error::Other(error)) => {
                    observed.peer_closed = Some(error.kind());
                    break;
                }
            }
        }
        stack.close(socket).expect("close");
    }
    *EXCHANGE.lock().unwrap() = Some(observed);
    idle(sys, Start::Boot);
}

/// Acts as the peer of the first socket: it answers the client once the client has sent and has
/// found no answer, and then closes the connection. Gives true when it has answered.
fn act_as_peer(socket: &mut FakeSocket, answered: bool) -> bool {
    if !answered && socket.sent.ends_with(b"PING\r\n") && socket.receive_waited {
        socket.receive.extend(b"PONG\r\n");
        return true;
    }
    if answered && socket.receive.is_empty() {
        socket.peer_closed = true;
    }
    answered
}

/// Runs the peer of the first socket until the run ends.
fn peer(system_end: &std::sync::atomic::AtomicBool) {
    let mut answered = false;
    while !system_end.load(std::sync::atomic::Ordering::SeqCst) {
        if let Some(socket) = SOCKETS.lock().unwrap().first_mut() {
            answered = act_as_peer(socket, answered);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The limit of a run that ends when its clients have their results (SPH-HOST-013). The run ends
/// long before it; the limit bounds only a run that hangs.
const LIMIT: Duration = Duration::from_secs(10);

/// Runs a system whose third and fourth tasks are `first` and `second`, with the peer thread, until
/// `done` holds.
fn run(first: fn(&HostSys, Start), second: fn(&HostSys, Start), done: fn() -> bool) -> RunEnd {
    SOCKETS.lock().unwrap().clear();
    let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let peer_ended = std::sync::Arc::clone(&ended);
    let peer_thread = std::thread::spawn(move || peer(&peer_ended));
    let system = System::new(&table(), vec![supervisor, driver, first, second]);
    let report = system.run_until(LIMIT, done);
    ended.store(true, std::sync::atomic::Ordering::SeqCst);
    peer_thread.join().expect("peer thread");
    report.end
}

/// The tests share the in-memory stack, so they run one after the other.
static SERIAL: Mutex<()> = Mutex::new(());

/// @relation(SPH-PORT-032, SPH-PORT-033, SPH-PORT-035, scope=function, role=Verifies)
#[test]
fn client_uses_a_tcp_socket_through_the_driver_task() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let end = run(exchange_client, idle, || {
        EXCHANGE.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(end, RunEnd::Stopped, "the client finished");
    let observed = EXCHANGE
        .lock()
        .unwrap()
        .clone()
        .expect("the client finished");
    assert!(
        observed.connect_would_block,
        "a pending connection gives the non-blocking result, not a wait"
    );
    assert!(
        observed.connect_calls <= CONNECT_SERVICES + 1,
        "the client retries only when the driver posts to it: {} calls",
        observed.connect_calls
    );
    assert!(observed.receive_would_block);
    assert_eq!(observed.received, b"PONG\r\n");
    assert_eq!(observed.peer_closed, Some(TcpErrorKind::PipeClosed));
    let sockets = SOCKETS.lock().unwrap();
    assert_eq!(
        sockets[0].remote,
        Some(SocketAddr::from((Ipv4Addr::new(192, 0, 2, 7), 4222)))
    );
    assert_eq!(sockets[0].sent, b"PING\r\n");
    assert!(sockets[0].closed);
}

/// The handle of the socket that the second instance of the first client opened.
static SECOND_HANDLE: Mutex<Option<Socket>> = Mutex::new(None);
/// The result of the operation of the other client on that socket.
static FOREIGN: Mutex<Option<Result<usize, NetError>>> = Mutex::new(None);
/// The number of sockets that the stack closed before the second instance opened its socket.
static CLOSED_BEFORE_SECOND: Mutex<Option<usize>> = Mutex::new(None);
static FIRST_INSTANCE_DONE: Mutex<bool> = Mutex::new(false);

/// The first instance opens two sockets and faults. The second instance, after its restart, opens
/// one socket.
fn restarting_client(sys: &HostSys, _start: Start) {
    let first_instance = !*FIRST_INSTANCE_DONE.lock().unwrap();
    let mut stack = RemoteStack::new(sys, DRIVER, NET_BIT);
    if first_instance {
        let _ = stack.socket().expect("first socket");
        let _ = stack.socket().expect("second socket");
        *FIRST_INSTANCE_DONE.lock().unwrap() = true;
        panic!("the first instance faults with two open sockets");
    }
    let socket = stack.socket().expect("a socket after the restart");
    let closed = SOCKETS.lock().unwrap().iter().filter(|s| s.closed).count();
    *CLOSED_BEFORE_SECOND.lock().unwrap() = Some(closed);
    *SECOND_HANDLE.lock().unwrap() = Some(socket);
    idle(stack.sys(), Start::Boot);
}

/// Waits for the socket of the other client, and tries to send on it.
fn foreign_client(sys: &HostSys, _start: Start) {
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    let mut deadline = sys.now_us();
    let mut socket = loop {
        if let Some(socket) = SECOND_HANDLE.lock().unwrap().take() {
            break socket;
        }
        deadline += 5_000;
        timer.arm(deadline);
        sys.recv(timer.bit(), false);
    };
    let result = {
        let mut stack = RemoteStack::new(sys, DRIVER, NET_BIT);
        match stack.send(&mut socket, b"not mine") {
            Ok(count) => Ok(count),
            Err(nb::Error::Other(error)) => Err(error),
            Err(nb::Error::WouldBlock) => panic!("an operation on a foreign socket is refused"),
        }
    };
    *FOREIGN.lock().unwrap() = Some(result);
    idle(sys, Start::Boot);
}

/// @relation(SPH-PORT-034, scope=function, role=Verifies)
#[test]
fn socket_belongs_to_one_client_instance() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let end = run(restarting_client, foreign_client, || {
        FOREIGN.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(end, RunEnd::Stopped, "the other client finished");
    assert_eq!(
        *CLOSED_BEFORE_SECOND.lock().unwrap(),
        Some(2),
        "the driver closes the sockets of the earlier instance before it serves the restarted one"
    );
    assert_eq!(*FOREIGN.lock().unwrap(), Some(Err(NetError::NotOwner)));
    let sockets = SOCKETS.lock().unwrap();
    assert_eq!(sockets.len(), 3);
    assert!(
        sockets[2].sent.is_empty(),
        "the refused send reaches no socket"
    );
}

/// @relation(SPH-PORT-033, scope=function, role=Verifies)
#[test]
fn connect_carries_an_ipv6_address() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let end = run(ipv6_client, idle, || {
        SOCKETS.try_lock().is_ok_and(|sockets| {
            sockets
                .first()
                .is_some_and(|socket| socket.remote.is_some())
        })
    });
    assert_eq!(end, RunEnd::Stopped, "the driver connected the socket");
    let remote = SocketAddr::from((Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 7), 4222));
    assert_eq!(SOCKETS.lock().unwrap()[0].remote, Some(remote));
}

fn ipv6_client(sys: &HostSys, _start: Start) {
    let mut stack = RemoteStack::new(sys, DRIVER, NET_BIT);
    let mut socket = stack.socket().expect("a free socket");
    let remote = SocketAddr::from((Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 7), 4222));
    let _ = stack.connect(&mut socket, remote);
    idle(stack.sys(), Start::Boot);
}
