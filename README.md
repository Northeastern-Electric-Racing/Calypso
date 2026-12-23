# Calypso
Custom CAN decoder to translate CAN messages to Zenoh protobuf encoded packets with low latency and a JSON configuration structure.

Foll developer guide here: https://nerdocs.atlassian.net/wiki/spaces/NER/pages/1815773187/Calypso+and+Odyssey+Definitions+Guide

Usage: run `-h` to see the full usage options and defaults.

### Develop setup

To test it on linux, please install:
- can-utils
- a Zenoh router/subscriber (e.g. `zenohd` and `z_sub`): https://zenoh.io


### Developing

Process for testing:  
- run a Zenoh subscriber on `NER_DATA/**` (e.g. `z_sub -k 'NER_DATA/**'`) and leave it open
- setup the can network:
    - `sudo ip link add dev vcan0 type vcan`
    - `sudo ip link set dev vcan0 up`

run ```cargo run -- -c vcan0``` (uses `./zenoh.json5` by default, override with `--zenoh-conf`)

To send a CAN message:
- `cansend vcan0 <ID_IN_HEX>#<PAYLOAD_IN_HEX>`
Ex. `cansend vcan0 702#01010101FFFFFFFF`  
Now view calypso interpret the can message and publish it to your subscriber

### Topic convention

- Decoded data is published to `NER_DATA/{topic}`, e.g. `NER_DATA/BMS/Pack/Voltage`
- Commands (with `-e`) are received on `NER_CMD/{key}/REQ`, where `{key}` is the encodable message's `key` in Odyssey-Definitions


### Simulation

The Zenoh simulator lives in [`calypso-sim/`](calypso-sim/) as its own standalone crate. See [calypso-sim/README.md](calypso-sim/README.md) for usage.
