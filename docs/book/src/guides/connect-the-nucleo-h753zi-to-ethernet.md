<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Connect the NUCLEO-H753ZI to Ethernet

This guide shows how to connect the NUCLEO-H753ZI to a host over a direct Ethernet link, and how to
check the network task of the demonstration system. The board has the address 192.168.77.2/24, which
the manifest of the demonstration states. The host interface needs the address 192.168.77.1/24.

## Prerequisites

- A NUCLEO-H753ZI with its ST-LINK connected to the host over USB.
- An Ethernet cable from the RJ45 connector CN14 of the board to an Ethernet interface of the host.
  A USB Ethernet adapter is sufficient. No switch or other network is necessary.
- `probe-rs`, `uv` and `python3`.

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

Find the serial number of the ST-LINK with `probe-rs list`. Then run:

```sh
just bench-nucleo-h753zi-eth <serial> <interface>
```

The recipe stops with a message when the interface does not have the address 192.168.77.1/24. Else
it flashes the system, reads the link line on the console, and sends ICMP echo requests and UDP
datagrams to the board. The last line is `bench-nucleo-h753zi-eth: each check passed`.

## Check the board by hand

After the recipe, the board runs the system. Ping the board through the interface:

```sh
ping -b <interface> 192.168.77.2      # macOS
ping -I <interface> 192.168.77.2      # Linux
```

Send datagrams to the UDP echo port 7:

```sh
python3 scripts/udp_echo_check.py <interface> 192.168.77.2 10
```

## When the link does not come up

- The console shows `net: the MAC did not start: no reference clock`: the 50 MHz clock of the PHY
  does not reach PA1. Check the solder bridges and the jumper JP6 of the board (UM2407, section
  7.6.7).
- The console shows `net: no accepted PHY at MDIO address 0`: the MDIO pins do not reach the PHY, or the
  PHY is not a LAN8742A.
- The console shows no `net: link up` line: the cable or the host interface has no link. On macOS,
  `ifconfig <interface>` shows `status: active` when the link is up.

## Related pages

- [Connect the FRDM-A-S32K358 to Ethernet](connect-the-frdm-a-s32k358-to-ethernet.md)
- [Demonstrations](../demos/demos.md)
- [The Ethernet MAC driver](../drivers/ethernet.md)
