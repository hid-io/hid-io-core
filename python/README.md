# HID-IO Python client

The asyncio client supports TLS sessions, daemon discovery, basic and admin
authentication, subscriptions, and optical queries on compatible devices.

```sh
python -m pip install .
python examples/info.py
python examples/optical.py <serial>
```

The examples use a localhost daemon and its basic authentication key.
Use `async with capnp.kj_loop()` around `HidIoClient.session()`.
The reconnecting `connect()` method owns its KJ loop until `disconnect()`.
Modern pycapnp requests are awaited directly. `nodes()` returns the node
The optical example uses the daemon admin key because terminal commands
require secure authorization.
sequence.

The daemon uses an ephemeral self-signed certificate. The client accepts
it by default only for loopback. Remote connections need a verifying TLS
context and an explicit local authentication key path.

Run tests with `python -m pytest`. Set `HIDIO_TEST_DAEMON=1` to include
a test against an existing daemon.
