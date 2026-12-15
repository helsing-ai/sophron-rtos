<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Connect the FRDM-A-S32K358 to Ethernet

This guide shows how to connect the FRDM-A-S32K358 to a host over Ethernet, and how to check the
network task of the demonstration system. The board has the address 192.168.77.3/24, which the
manifest of the demonstration states. The host interface needs the address 192.168.77.1/24. The host
can be a remote machine that you reach over SSH: the recipe needs only the probe and the interface
on that machine.

## Prerequisites

- An FRDM-A-S32K358, with a USB cable to its on-board PEmicro probe.
- An Ethernet cable from the RJ45 connector J7 of the board to an Ethernet interface of the host,
  directly or through an unmanaged switch. A USB Ethernet adapter is sufficient.
- `rust-nm` and `python3`. The machine of the probe needs `pegdbserver_console` and `python3`.

## Give the host interface its address

The commands need administrator rights. Replace `<interface>` with the name of your Ethernet interface.

On macOS:

```sh
sudo ifconfig <interface> inet 192.168.77.1 netmask 255.255.255.0
```

On Linux:

```sh
sudo ip address add 192.168.77.1/24 dev <interface>
sudo ip link set <interface> up
```

The address is not permanent. To keep it, give it in the network settings of the operating system.

## Run the bench recipe

Find the serial number of the probe with `pegdbserver_console -showhardware`. Then run:

```sh
just bench-s32k3-eth <serial> <interface>
```

If the probe and the interface are on a remote machine, give the machine as the last argument, for
example `just bench-s32k3-eth <serial> eth0 user@bench-host`.

The recipe stops with a message when the interface does not have the address 192.168.77.1/24. Else
it flashes the system, reads the start line and the link line on the RTT console, and sends ICMP echo
requests and UDP datagrams to the board while the system runs. The last line is
`bench-s32k3-eth: each check passed`.

## Check the board by hand

After the recipe, the board runs the system. Ping the board through the interface:

```sh
ping -b <interface> 192.168.77.3      # macOS
ping -I <interface> 192.168.77.3      # Linux
```

Send datagrams to the UDP echo port 7:

```sh
python3 scripts/udp_echo_check.py <interface> 192.168.77.3 10
```

To read the console of the running system, start the PEmicro server with `-attachonly`. A connection
with a reset runs the reset script of the server, which writes the SRAM that holds the data of the
tasks.

## When the link does not come up

- The console shows `net: the MAC did not start: no reference clock`: the 50 MHz clock does not
  reach PTC19, so the chip layer left the RMII clocks of the GMAC on FIRC.
- The console shows `net: no accepted PHY at MDIO address 0`: the MDIO pins do not reach the PHY, or
  the PHY is not a KSZ8091.
- The console shows no `net: link up` line: the cable or the host interface may have no link. On macOS,
  `ifconfig <interface>` shows `status: active` when the link is up.

## Related pages

- [Connect the NUCLEO-H753ZI to Ethernet](connect-the-nucleo-h753zi-to-ethernet.md)
- [The Ethernet MAC driver](../drivers/ethernet.md)
- [Demonstrations](../demos/demos.md)
