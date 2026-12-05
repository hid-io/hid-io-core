'''
HID-IO Python Client Library
'''

# Copyright (C) 2019-2020 by Jacob Alexander
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in all
# copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

import asyncio
import ipaddress
import logging
import ssl
import uuid
from contextlib import asynccontextmanager
from pathlib import Path

import capnp
from pygtail import Pygtail

_SCHEMA = Path(__file__).resolve().parents[1] / "schema"
hidio_capnp = capnp.load(str(_SCHEMA / "hidio.capnp"))
keyboard_capnp = capnp.load(str(_SCHEMA / "keyboard.capnp"))
logger = logging.getLogger(__name__)


class NodesSubscriberImpl(hidio_capnp.HidIo.NodesSubscriber.Server):
    def __init__(self, client):
        self.client = client

    async def nodesUpdate(self, nodes, **kwargs):
        self.client.on_nodesupdate(nodes)


class _OpticalSubscriber(keyboard_capnp.Keyboard.Subscriber.Server):
    def __init__(self):
        self.reading = asyncio.get_running_loop().create_future()

    async def update(self, signal, **kwargs):
        if signal.data.which() != "cli" or self.reading.done():
            return
        for line in signal.data.cli.output.splitlines():
            key, separator, value = line.partition("=")
            if key == "PA1" and separator and value.isascii() and value.isdecimal():
                count = int(value)
                if 0 <= count <= 4095:
                    self.reading.set_result(count)
                    return



def _loopback(host):
    if host == "localhost":
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


class HidIoClient:
    """Async HID-IO RPC connection with session and reconnecting interfaces."""

    AUTH_NONE = "None"
    AUTH_BASIC = "Basic"
    AUTH_ADMIN = "Admin"

    def __init__(self, client_name):
        self.client_name = client_name
        self.serial = uuid.uuid4().hex
        self.client = self.cap = self.port = None
        self.version_info = self.daemon_name = None
        self.core_log_files = []
        self.core_current_log_file = self.core_current_log_file_offset = None
        self.retry_connection = False

    @asynccontextmanager
    async def session(
        self, auth=AUTH_NONE, addr="localhost", port=7185, *,
        ssl_context=None, key_path=None, timeout=3, follow_logs=False,
    ):
        """Open one session. The caller must enter capnp.kj_loop() first."""
        if auth not in (self.AUTH_NONE, self.AUTH_BASIC, self.AUTH_ADMIN):
            raise ValueError("Unknown HID-IO authentication level")
        if self.client is not None:
            raise RuntimeError("Client already has an open session")
        local = _loopback(addr)
        if ssl_context is None:
            if not local:
                raise ValueError("Remote HID-IO connections require a verified TLS context")
            # The daemon generates a fresh self-signed certificate on startup.
            ssl_context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            ssl_context.check_hostname = False
            ssl_context.verify_mode = ssl.CERT_NONE
        elif not local and (not ssl_context.check_hostname or ssl_context.verify_mode != ssl.CERT_REQUIRED):
            raise ValueError("Remote HID-IO connections require certificate and hostname verification")
        if not local and auth != self.AUTH_NONE and key_path is None:
            raise ValueError("Remote authentication requires an explicit local key path")

        tasks = []
        stream = None
        connected = False
        try:
            async with asyncio.timeout(timeout):
                stream = await capnp.AsyncIoStream.create_connection(
                    host=addr, port=int(port), ssl=ssl_context, server_hostname=addr,
                )
                self.client = capnp.TwoPartyClient(stream)
                self.cap = self.client.bootstrap().cast_as(hidio_capnp.HidIoServer)
                self.version_info = (await self.cap.version()).version
                self.daemon_name = (await self.cap.name()).name
                if auth != self.AUTH_NONE:
                    uid = (await self.cap.id()).id
                    if key_path is None:
                        key_info = (await self.cap.key()).key
                        key_path = key_info.basicKeyPath if auth == self.AUTH_BASIC else key_info.authKeyPath
                    key = Path(key_path).read_text(encoding="utf-8")
                    request = self.cap.basic_request() if auth == self.AUTH_BASIC else self.cap.auth_request()
                    request.info.type = "hidioApi"
                    request.info.name = self.client_name
                    request.info.serial = self.serial
                    request.info.id = uid
                    request.key = key
                    self.port = (await request.send()).port
                    subscriber = NodesSubscriberImpl(self)
                    # Retain the capability for the lifetime of the session.
                    subscribed = await self.port.subscribeNodes(subscriber=subscriber)
                    _subscription = subscribed.subscription
                if follow_logs and local:
                    self.core_log_files = list((await self.cap.logFiles()).paths)
                    self.core_current_log_file = next(
                        (path for path in self.core_log_files if "rCURRENT" in Path(path).name), None,
                    )
                    if self.core_current_log_file:
                        self.core_current_log_file_offset = f"{self.core_current_log_file}.offset.{self.serial}"
                        tasks.append(asyncio.create_task(self._follow_logs()))
            connected = True
            await self.on_connect(self.cap, self.port)
            yield self
        finally:
            for task in tasks:
                task.cancel()
            if tasks:
                await asyncio.gather(*tasks, return_exceptions=True)
            if self.client is not None:
                self.client.close()
            elif stream is not None:
                stream.close()
            self.client = self.cap = self.port = None
            self.version_info = self.daemon_name = None
            if connected:
                await self.on_disconnect()

    async def connect(self, auth=AUTH_NONE, addr="localhost", port=7185, **options):
        """Reconnect until disconnect() is requested. Owns the KJ loop."""
        self.retry_connection = True
        try:
            async with capnp.kj_loop():
                while self.retry_connection:
                    try:
                        async with self.session(auth, addr, port, **options):
                            if self.client is not None:
                                await self.client.on_disconnect()
                    except (OSError, TimeoutError, capnp.KjException) as error:
                        if self.retry_connection:
                            logger.warning("HID-IO connection ended: %s", error)
                    if self.retry_connection:
                        await asyncio.sleep(1)
        finally:
            self.retry_connection = False

    async def disconnect(self, retry_connection=False):
        self.retry_connection = retry_connection
        if self.client is not None:
            self.client.close()

    async def _follow_logs(self):
        while True:
            try:
                entries = await asyncio.to_thread(
                    lambda: list(Pygtail(
                        self.core_current_log_file, offset_file=self.core_current_log_file_offset,
                    ))
                )
                for entry in entries:
                    self.on_core_log_entry(entry)
            except OSError as error:
                logger.debug("Unable to read HID-IO log: %s", error)
            await asyncio.sleep(0.5)

    def reset_corelog_followposition(self):
        if self.core_current_log_file_offset is not None:
            Path(self.core_current_log_file_offset).unlink(missing_ok=True)

    def capability_hidioserver(self):
        return self.cap

    async def capability_authenticate(self):
        return self.port

    def retry_connection_status(self):
        return self.retry_connection

    def version(self):
        return self.version_info

    def name(self):
        return self.daemon_name

    async def nodes(self):
        return (await self.port.nodes()).nodes if self.port is not None else []

    async def read_optical(self, node, timeout=3):
        """Ask a compatible keyboard destination for one PA1 ADC sample."""
        if str(node.type) not in ("usbKeyboard", "bleKeyboard"):
            raise ValueError("Select a keyboard destination")
        keyboard = node.node.keyboard
        subscriber = _OpticalSubscriber()
        async with asyncio.timeout(timeout):
            subscribed = await keyboard.subscribe(subscriber=subscriber, options=[{"type": "cliOutput"}])
            _subscription = subscribed.subscription
            await keyboard.cliCommand(command="optical")
            return await subscriber.reading

    async def on_connect(self, cap, cap_auth):
        """Override to handle successful connections."""

    async def on_disconnect(self):
        """Override to handle session shutdown."""

    def on_nodesupdate(self, nodes):
        """Override to handle node-list notifications."""

    def on_core_log_entry(self, entry):
        """Override to handle local log lines when follow_logs is enabled."""
