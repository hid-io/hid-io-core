"""Compare one firmware trigger at Linux evdev on native and UHID keyboards."""
import argparse
import csv
import fcntl
import os
from pathlib import Path
import select
import statistics
import struct
import time

EVENT = struct.Struct("@llHHi")
EVIOCSCLOCKID = 0x400445a0
KEY_F13 = 183


def virtual(name):
    matches = [p.name for p in Path("/sys/class/input").glob("event*")
               if (p / "device/name").read_text().strip() == name]
    if len(matches) != 1:
        raise RuntimeError(f"Expected one {name}, found {matches}")
    return Path("/dev/input") / matches[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--edges", type=int, default=200)
    parser.add_argument("--csv", type=Path, required=True)
    parser.add_argument("--native-only", action="store_true", help="benchmark only native USB")
    parser.add_argument("--native-device", type=Path, required=True)
    parser.add_argument("--hidio-device", type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.edges <= 2000:
        parser.error("--edges must be within 1–2000")
    native = args.native_device
    paths = [native] if args.native_only else [native, virtual("HID-IO Virtual Keyboard")]
    print("Devices:", *paths)
    hid = os.open(args.hidio_device, os.O_RDWR)
    fds = [os.open(path, os.O_RDONLY | os.O_NONBLOCK) for path in paths]
    rows = []
    try:
        for fd in fds:
            fcntl.ioctl(fd, EVIOCSCLOCKID, struct.pack("@i", time.CLOCK_MONOTONIC))
        for index in range(args.edges + 20):
            state = int(index % 2 == 0)
            report = bytes([0, 0, 3, 2, 0, state]).ljust(65, b"\0")
            started = time.monotonic_ns()
            os.write(hid, report)
            arrived = {}
            deadline = time.monotonic() + 1
            while len(arrived) < len(fds):
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError(f"Missing keyboard event on edge {index}: {arrived}")
                ready, _, _ = select.select(fds, [], [], remaining)
                for fd in ready:
                    for sec, usec, typ, code, value in EVENT.iter_unpack(os.read(fd, 32 * EVENT.size)):
                        if typ == 1 and code == KEY_F13 and value == state:
                            arrived[fd] = sec * 1_000_000_000 + usec * 1000
            if index >= 20:
                first = arrived[fds[0]]
                row = (index - 20, state, (first - started) / 1000)
                if not args.native_only:
                    second = arrived[fds[1]]
                    row += ((second - started) / 1000, (second - first) / 1000)
                rows.append(row)
            time.sleep(0.02)
    finally:
        os.write(hid, bytes([0, 0, 3, 2, 0, 0]).ljust(65, b"\0"))
        for fd in [hid, *fds]:
            os.close(fd)
    with args.csv.open("w", newline="") as file:
        writer = csv.writer(file)
        headers = ("edge", "pressed", "native_us")
        if not args.native_only:
            headers += ("virtual_us", "delta_us")
        writer.writerow(headers)
        writer.writerows(rows)
    labels = ("native",) if args.native_only else ("native", "virtual", "virtual minus native")
    for column, label in enumerate(labels, 2):
        values = sorted(row[column] for row in rows)
        print(f"{label}: median {statistics.median(values):.1f} µs,"
              f" p95 {values[(95 * len(values) + 99) // 100 - 1]:.1f} µs")


if __name__ == "__main__":
    main()
