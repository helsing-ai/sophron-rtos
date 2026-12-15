# @relation(DEMO-S32K3-002, DEMO-S32K3-013, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Tests of the debug session of the FRDM-A-S32K358 bench through the PEmicro server.

Each test of a session replaces the server with a fake GDB remote protocol server on a thread, and
records each packet that the session sends. The tests need no probe and no PEmicro server.
"""

import io
import socket
import sys
import threading
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import pemicro_session  # noqa: E402


class FakeServer:
    """A GDB remote protocol server that answers each packet from a small memory."""

    def __init__(self):
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.packets: list[str] = []
        self.memory = {0x20410800: bytes(range(16)), 0x40274004: (0x1234).to_bytes(4, "little")}
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        connection, _ = self.listener.accept()
        with connection, self.listener:
            self.answer(connection)

    def answer(self, connection: socket.socket):
        buffer = b""
        while True:
            received = connection.recv(65536)
            if not received:
                return
            buffer += received
            while True:
                buffer = buffer.lstrip(b"+")
                if buffer.startswith(pemicro_session.INTERRUPT):
                    buffer = buffer[1:]
                    self.packets.append("interrupt")
                    connection.sendall(pemicro_session.packet("T02"))
                    continue
                end = buffer.find(b"#")
                if not buffer.startswith(b"$") or end < 0 or len(buffer) < end + 3:
                    break
                data = buffer[1:end].decode()
                buffer = buffer[end + 3 :]
                self.packets.append(data)
                reply = self.reply(data)
                if reply is not None:
                    connection.sendall(b"+" + pemicro_session.packet(reply))

    def reply(self, data: str) -> str | None:
        if data == "c":
            return None
        if data.startswith("m"):
            address, length = (int(field, 16) for field in data[1:].split(","))
            for base, content in self.memory.items():
                if base <= address < base + len(content):
                    return content[address - base : address - base + length].hex()
            return "E01"
        if data in ("?",):
            return "S05"
        return "OK"


class Server(unittest.TestCase):
    """@relation(DEMO-S32K3-002, scope=class, role=Verifies)"""

    def test_the_server_selects_the_probe_by_its_serial_number(self):
        command = pemicro_session.server_command("PEMF000000", "-attachonly")
        self.assertIn("-port=PEMF000000", command)
        self.assertIn("-device=NXP_S32K3xx_S32K358", command)
        self.assertEqual(command[-1], "-attachonly")

    def test_the_programmer_needs_the_verification_of_the_server(self):
        result = mock.Mock(returncode=0, stdout="Finished programming\n", stderr="")
        with mock.patch.object(pemicro_session.subprocess, "run", return_value=result):
            with self.assertRaises(pemicro_session.SessionError):
                pemicro_session.program("PEMF000000", "release.srec")

    def test_the_programmer_writes_the_whole_file_with_no_gdb_load(self):
        result = mock.Mock(returncode=0, stdout="Checksum Verification Successful.\n", stderr="")
        with mock.patch.object(pemicro_session.subprocess, "run", return_value=result) as run:
            pemicro_session.program("PEMF000000", "release.srec")
        command = run.call_args.args[0]
        self.assertIn("-programmingtype=0", command)
        self.assertIn("-quitafterprogramming", command)
        self.assertTrue(any(option.startswith("-flashobjectfile=/") for option in command))


class Session(unittest.TestCase):
    """@relation(DEMO-S32K3-013, scope=class, role=Verifies)"""

    def setUp(self):
        self.process = mock.Mock()
        self.process.poll.return_value = None

    def run_session(self, lines: list[str]) -> tuple[FakeServer, str]:
        server = FakeServer()
        output = io.StringIO()
        with (
            mock.patch.object(pemicro_session, "SERVER_PORT", server.port),
            mock.patch.object(pemicro_session.subprocess, "Popen", return_value=self.process),
            redirect_stdout(output),
        ):
            pemicro_session.run("PEMF000000", lines)
        return server, output.getvalue()

    def test_a_connection_resets_the_chip_and_clears_the_vector_catch(self):
        server, _ = self.run_session(["connect", "detach"])
        reset = "qRcmd," + b"reset".hex()
        self.assertEqual(server.packets[:3], ["?", reset, "Me000edfc,4:00000001"])

    def test_an_attach_halts_the_core_and_does_not_reset_it(self):
        server, _ = self.run_session(["attach", "detach"])
        self.assertEqual(server.packets[:3], ["?", "c", "interrupt"])
        self.assertNotIn("qRcmd," + b"reset".hex(), server.packets)

    def test_a_read_prints_the_address_and_each_value(self):
        _, output = self.run_session(["connect", "read32 0x40274004", "read8 0x20410801 2"])
        self.assertIn("40274004 = 00001234", output)
        self.assertIn("20410801 = 01 02", output)

    def test_a_read_while_the_core_runs_is_refused(self):
        with self.assertRaises(pemicro_session.SessionError):
            self.run_session(["connect", "go", "read32 0x40274004"])

    def test_the_session_halts_a_running_core_before_it_detaches(self):
        server, _ = self.run_session(["connect", "go"])
        self.assertEqual(server.packets[-3:], ["c", "interrupt", "D"])

    def test_a_refused_read_fails_the_session(self):
        with self.assertRaises(pemicro_session.SessionError):
            self.run_session(["connect", "read32 0x00000010"])

    def test_a_failed_command_stops_the_server(self):
        with self.assertRaises(pemicro_session.SessionError):
            self.run_session(["connect", "read32 0x00000010"])
        self.process.terminate.assert_called_once()

    def test_a_server_that_does_not_stop_is_killed(self):
        self.process.wait.side_effect = [pemicro_session.subprocess.TimeoutExpired("server", 1), 0]
        with self.assertRaises(pemicro_session.SessionError):
            self.run_session(["connect", "read32 0x00000010"])
        self.process.kill.assert_called_once()

    def test_a_detached_session_does_not_stop_the_server_again(self):
        self.run_session(["connect", "detach"])
        self.process.terminate.assert_not_called()

    def test_a_second_connection_needs_a_detach_first(self):
        with self.assertRaises(pemicro_session.SessionError):
            self.run_session(["connect", "attach"])
        self.process.terminate.assert_called_once()

    def test_a_command_needs_a_connection(self):
        with self.assertRaises(pemicro_session.SessionError):
            self.run_session(["read32 0x40274004"])


if __name__ == "__main__":
    unittest.main()
