"""Run a tray qualification against a private StatusNotifierWatcher bus."""
import asyncio
import sys

from dbus_next import PropertyAccess
from dbus_next.aio import MessageBus
from dbus_next.service import ServiceInterface, dbus_property, method


class Watcher(ServiceInterface):
    def __init__(self):
        super().__init__("org.kde.StatusNotifierWatcher")
        self.items = []

    @method()
    def RegisterStatusNotifierItem(self, service: "s"):
        self.items.append(service)

    @dbus_property(access=PropertyAccess.READ)
    def IsStatusNotifierHostRegistered(self) -> "b":
        return True

    @dbus_property(access=PropertyAccess.READ)
    def RegisteredStatusNotifierItems(self) -> "as":
        return self.items

    @dbus_property(access=PropertyAccess.READ)
    def ProtocolVersion(self) -> "i":
        return 0


async def main(binary):
    bus = await MessageBus().connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    await bus.request_name("org.kde.StatusNotifierWatcher")
    process = await asyncio.create_subprocess_exec(binary, "--qualify")
    try:
        await asyncio.wait_for(process.wait(), timeout=20)
        if process.returncode or len(watcher.items) != 1:
            raise RuntimeError(
                f"Tray returned {process.returncode}; expected one registration, got {watcher.items!r}"
            )
        print(f"StatusNotifierWatcher registered {watcher.items[0]}")
    finally:
        if process.returncode is None:
            process.kill()
            await process.wait()
        bus.disconnect()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: qualify-linux.py <tray-binary>")
    asyncio.run(main(sys.argv[1]))
