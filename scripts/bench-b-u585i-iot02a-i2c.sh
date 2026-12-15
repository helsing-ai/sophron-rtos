#!/usr/bin/env bash
# @relation(DEMO-U5-IOT-009, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
# Runs the I2C bring-up system of the B-U585I-IOT02A on the board, through its on-board STLINK-V3E, and
# checks that each I2C device of the board declaration acknowledged (DEMO-U5-IOT-009). The script
# builds and checks the images. The check runs where the probe is: on this machine, or with `host` on
# the machine that SSH reaches by that name, which needs probe-rs, python3 and uv but no Rust
# toolchain. It selects the probe and the serial port by the serial number of the STLINK-V3E, and
# touches no other probe.
#
# Usage: bench-b-u585i-iot02a-i2c.sh <serial-number> [<seconds>] [<host>]
set -euo pipefail
serial=${1:?the serial number of the STLINK-V3E}
seconds=${2:-5}
host=${3:-}
out=target/b-u585i-iot02a

mkdir -p "$out"
./scripts/check-b-u585i-iot02a-i2c-images.sh > "$out/i2c-check.log"
arguments=("$serial" "$seconds" i2c.hex)

if [[ -z $host ]]; then
  cp scripts/u5_bench.py scripts/u5_i2c_bench.py "$out/"
  cd "$out"
  exec uv run --quiet --no-project --with pyserial python u5_i2c_bench.py "${arguments[@]}"
fi
remote=sophron-b-u585i-iot02a
ssh "$host" "mkdir -p $remote"
scp -q "$out"/i2c.hex scripts/u5_bench.py scripts/u5_i2c_bench.py "$host:$remote/"
ssh "$host" "cd $remote && uv run --quiet --no-project --with pyserial python u5_i2c_bench.py ${arguments[*]}"
