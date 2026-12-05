"""Read one PA1 sample through the HID-IO daemon."""

import argparse
import asyncio

import capnp
from hidiocore.client import HidIoClient


async def main(serial):
    async with capnp.kj_loop():
        async with HidIoClient("HID-IO optical readout").session(HidIoClient.AUTH_ADMIN) as client:
            async with asyncio.timeout(5):
                while not (devices := [node for node in await client.nodes() if node.serial == serial and str(node.type) in ("usbKeyboard", "bleKeyboard")]):
                    await asyncio.sleep(0.25)
            if len(devices) != 1:
                raise RuntimeError(f"Expected one matching keyboard, found {len(devices)}")
            print(await client.read_optical(devices[0]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", help="serial listed by info.py for firmware supporting optical")
    asyncio.run(main(parser.parse_args().serial))
