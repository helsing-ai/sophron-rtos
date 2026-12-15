#!/usr/bin/env bash
# @relation(SPH-DBG-040, SPH-DBG-041, SPH-DBG-042, DEMO-QEMU-004, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs gdb through the debug proxy against the QEMU demonstration system on mps2-an386, stops at a
# breakpoint in the hello task, and checks that gdb shows each task as a named thread with the
# location where it waits.
set -euo pipefail
images=target/thumbv7em-none-eabihf/release
command -v arm-none-eabi-gdb > /dev/null || { echo "gdb-proxy: arm-none-eabi-gdb is not on the PATH" >&2; exit 1; }
log_dir=target/qemu
mkdir -p "$log_dir"
server_port=3340
proxy_port=3341
# The emulator clock counts instructions, so the load of the host does not change the run (DEMO-QEMU-004).
qemu-system-arm -M mps2-an386 -nographic -monitor none -icount shift=5,sleep=off \
  -semihosting-config enable=on,target=native -serial "file:$log_dir/gdb-uart0.log" \
  -kernel "$images/kernel-qemu-an386" \
  -device "loader,file=$images/supervisor" -device "loader,file=$images/console" \
  -device "loader,file=$images/hello" -device "loader,file=$images/faults" \
  -device "loader,file=$images/disk" -device "loader,file=$images/writer" \
  -device "loader,file=$images/reader" -device "loader,file=$images/record" \
  -gdb "tcp:127.0.0.1:$server_port" -S > "$log_dir/gdb-qemu.log" 2>&1 &
qemu=$!
trap 'kill $qemu ${proxy:-} 2>/dev/null || true' EXIT
sleep 1
./target/debug/sophron-gdb "$images/kernel-qemu-an386" "127.0.0.1:$server_port" \
  "127.0.0.1:$proxy_port" > "$log_dir/gdb-proxy.log" 2>&1 &
proxy=$!
sleep 1
timeout 60 arm-none-eabi-gdb -q -batch \
  -ex 'set pagination off' -ex 'set confirm off' \
  -ex "file $images/kernel-qemu-an386" \
  -ex "add-symbol-file $images/supervisor" -ex "add-symbol-file $images/console" \
  -ex "add-symbol-file $images/hello" \
  -ex "target extended-remote 127.0.0.1:$proxy_port" \
  -ex 'hbreak hello::image::task_main' -ex 'continue' \
  -ex 'info threads' -ex 'thread 3' -ex 'bt 2' -ex 'detach' \
  > "$log_dir/gdb.log" 2>&1
cat "$log_dir/gdb.log"
for expected in 'Thread 2 [(]supervisor[)] .* in hs_sophron_task_rt::svc::supervisor_call' \
  'Thread 3 [(]console[)] .* in hs_sophron_task_rt::svc::supervisor_call' \
  'Thread 4 [(]hello[)] .*now_us' \
  '#1 .* in hs_sophron_task_rt::svc::system_call'; do
  if ! grep -qE "$expected" "$log_dir/gdb.log"; then
    echo "gdb-proxy: gdb did not show: $expected" >&2
    exit 1
  fi
done
echo "gdb-proxy: each task is a named thread with its registers"
