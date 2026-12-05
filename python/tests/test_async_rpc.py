import asyncio
import ssl
import subprocess

import capnp
import pytest

from hidiocore.client import HidIoClient, hidio_capnp, keyboard_capnp


class Keyboard(keyboard_capnp.Keyboard.Server):
    async def subscribe(self, subscriber, options, **kwargs):
        assert str(options[0].type) == "cliOutput"
        self.subscriber = subscriber
        return keyboard_capnp.Keyboard.Subscription.Server()

    async def cliCommand(self, command, **kwargs):
        assert command == "optical"
        await self.subscriber.update(signal={"data": {"cli": {"output": "PA1=3760\n"}}})


class Port(hidio_capnp.HidIo.Server):
    async def subscribeNodes(self, subscriber, **kwargs):
        await subscriber.nodesUpdate(nodes=[])
        return hidio_capnp.HidIo.NodesSubscription.Server()

    async def nodes(self, **kwargs):
        return [{"type": "usbKeyboard", "name": "Keyboard", "node": {"keyboard": Keyboard()}}]


class Daemon(hidio_capnp.HidIoServer.Server):
    async def version(self, **kwargs):
        return {"version": "test"}

    async def name(self, **kwargs):
        return "HID-IO test server"

    async def id(self, **kwargs):
        return 12

    async def alive(self, **kwargs):
        return True

    async def basic(self, info, key, **kwargs):
        assert key == "example-key" and info.id == 12 and str(info.type) == "hidioApi"
        return Port()


def test_tls_session_authentication_discovery_and_optical(tmp_path):
    cert = tmp_path / "cert.pem"
    key = tmp_path / "key.pem"
    auth = tmp_path / "auth.key"
    auth.write_text("example-key")
    subprocess.run([
        "openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-subj", "/CN=localhost", "-keyout", str(key), "-out", str(cert),
    ], check=True, capture_output=True)

    async def run():
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert, key)

        async def connection(stream):
            server = capnp.TwoPartyServer(stream, bootstrap=Daemon())
            try:
                await server.on_disconnect()
            finally:
                server.close()

        async with capnp.kj_loop():
            server = await capnp.AsyncIoStream.create_server(connection, "127.0.0.1", 0, ssl=context)
            port = server.sockets[0].getsockname()[1]
            try:
                client = HidIoClient("test")
                async with client.session(addr="127.0.0.1", port=port):
                    assert client.name() == "HID-IO test server"
                    assert client.version().version == "test"
                    assert (await client.capability_hidioserver().alive()).alive
                    assert await client.nodes() == []
                assert client.capability_hidioserver() is None
                async with client.session(client.AUTH_BASIC, "127.0.0.1", port, key_path=auth):
                    nodes = await client.nodes()
                    assert len(nodes) == 1
                    assert await client.read_optical(nodes[0]) == 3760
            finally:
                server.close()
                await server.wait_closed()

    asyncio.run(run())


def test_remote_requires_certificate_verification():
    async def run():
        async with capnp.kj_loop():
            with pytest.raises(ValueError, match="verified TLS"):
                async with HidIoClient("test").session(addr="example.com"):
                    pytest.fail("Unexpected connection")
    asyncio.run(run())


def test_reconnect_and_disconnect(monkeypatch):
    from contextlib import asynccontextmanager

    async def run():
        client = HidIoClient("retry")
        calls = []

        @asynccontextmanager
        async def session(*args, **options):
            calls.append(args)
            if len(calls) == 1:
                raise OSError("temporarily unavailable")
            await client.disconnect()
            yield client

        monkeypatch.setattr(client, "session", session)
        await client.connect()
        assert len(calls) == 2
        assert not client.retry_connection_status()

    asyncio.run(run())


def test_session_validation_and_optical_filtering():
    from types import SimpleNamespace

    async def run():
        client = HidIoClient("validation")
        async with capnp.kj_loop():
            with pytest.raises(ValueError, match="authentication level"):
                async with client.session("invalid"):
                    pytest.fail("Unexpected connection")
            with pytest.raises(ValueError, match="explicit local key"):
                async with client.session(
                    client.AUTH_BASIC, "example.com", ssl_context=ssl.create_default_context()
                ):
                    pytest.fail("Unexpected connection")
            with pytest.raises(ValueError, match="Select a keyboard"):
                await client.read_optical(SimpleNamespace(type="hidioDaemon", name="daemon"))
            client.reset_corelog_followposition()

    asyncio.run(run())
