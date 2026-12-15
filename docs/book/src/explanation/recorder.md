<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The recorder demonstration

Status: Demonstration. Run it with `just demo-recorder`.

This document explains how the recorder demonstration joins the storage crates, the encryption of
the volume and a block driver task, and what it shows about the debug aids.

## 1. The structure

```
 sensor (safety, 100 Hz)        recorder (QM)                      storage (QM block driver)
 attitude sample ---- ring ---> JSON text, MCAP records   requests  EncryptedDevice (AES-256-XTS)
                                exFAT file 00000001.mcap ---------> FileBlockDevice
                                RemoteBlockDevice                    build/recorder-volume.img
```

- **The sensor** is a safety task. It publishes 200 attitude samples at 100 Hz into a ring, and
  waits for nothing from the QM band.
- **The recorder** is a QM task in a `no_std` library. It reads the ring every 50 ms, writes each
  sample as a JSON message of an MCAP recording, and writes the recording into a file of the exFAT
  crate. It holds no device. Its block device is `RemoteBlockDevice`, which sends each operation to
  the block driver task, so the exFAT crate runs on it without a change.
- **The block driver task** owns the volume: an AES-256-XTS device over a file of the host. It
  serves the recorder only, and the manifest gives the recorder the whole volume.
- **The account** of the recorder adds the samples that the sensor published before the recorder
  started, and the samples that the ring overwrote before the recorder read them. A ring reader
  starts at the next push, so the recorder takes the count of samples before its start from the
  sequence number of the first sample that it reads. Each published sample is in the recording or
  in the drop count.

## 2. What the demonstration shows

| Observation | Evidence |
| --- | --- |
| The volume file holds no plaintext | The test finds no topic name, no JSON key and no file system name in `build/recorder-volume.img`, and the volume does not mount without the key |
| Host tools read the recording | The reference MCAP reader reads the file through the key, with the messages in sequence order |
| Each sample is accounted for | Recorded samples plus dropped samples equal the samples that the sensor published, also when the recorder starts late. After a restart of the recorder, the sum is not more than the published samples |
| The tasks build for a target | The `cross` recipe builds the task library for `thumbv7em-none-eabihf` |

## 3. Debug and trace views

- **Scheduler trace.** `just demo-recorder` writes `build/recorder-trace.json`. In the Perfetto user
  interface, each task has a named track. Each request of the recorder is a flow to the `storage`
  track, so the trace shows the time that the encryption and the file take, and that the recorder
  waits for the block driver task.
- **Host debugger.** Each task thread has the name of its task, so `lldb` or `gdb` on
  `target/debug/sophron-recorder` lists `sensor`, `recorder` and `storage` by name. A breakpoint in
  `hs_sophron_device_cores::fde` stops the block driver task in the encryption of a block.
- **Profiler.** A sampling profiler, for example `samply`, gives a profile for each named thread.

## 4. The recorder parts

| Item | Value |
| --- | --- |
| Crate | `hs-sophron-recorder`, in `demos/recorder-parts` |
| Profile | `baseline` |
| Features | none |
| Requirements | `DEMO-REC`, in `docs/requirements/demos/15-recorder-parts.sdoc` |
| Used by | the recorder task of the recorder demonstration (`demos/recorder/tasks/src/tasks.rs`) |

The recorder parts name and select the recording sessions on an exFAT volume, and buffer the
samples between the producers and the medium. The crate holds pure policy. It holds no task, no
manifest and no bus type, so the author of a system puts the code into the task shells that the
manifest of the system declares. The crate is `no_std`, and does not allocate.

- The module `session` gives each recording a distinct name that does not depend on a clock
  (DEMO-REC-004). A name is the session number in eight digits, followed by `.mcap`. The function
  `format_name` writes a name, and `parse_name` reads one. The type `Scan` observes each name in a
  directory, and gives `next_session`, `oldest` and `newest`.
- The module `ring` gives `Ring<N>`, a byte ring with all-or-nothing writes. An offer to the ring
  does not block the producer. When the ring cannot accept a record, it drops the record and counts
  the drop (DEMO-REC-003).

The session management deletes whole recordings, oldest first, when the medium is full. It never
selects the session that it writes (DEMO-REC-002). The storage crates let the recorder commit data at
an interval that it chooses, and close a session before the session reaches a size limit of the
file system (DEMO-REC-005).

```rust
use hs_sophron_recorder::session::{NAME_LEN, Scan, format_name};

let mut scan = Scan::new();
for name in ["00000001.mcap", "00000002.mcap", "notes.txt"] {
    scan.observe(name);
}
let mut buf = [0u8; NAME_LEN];
let name = format_name(scan.next_session(), &mut buf); // "00000003.mcap"
```

## 5. Limits

- One block moves in four requests of 128 bytes, because a request carries at most 128 bytes. A
  target driver would move a block by DMA into a region that it shares with its client. The client
  code does not change.
- The key of the demonstration volume is in the source. A product key comes from the key store of
  the platform.
- The host port charges wall-clock time. The slices of the trace are not a measure of the execution
  time on a target.
