"""Optional test against a running hid-io-core daemon."""

import os
from pathlib import Path
import subprocess
import sys

import pytest


@pytest.mark.skipif(os.getenv("HIDIO_TEST_DAEMON") != "1", reason="requires a running HID-IO daemon")
def test_daemon_client():
    subprocess.run(
        [sys.executable, str(Path(__file__).with_name("example.py"))],
        check=True, timeout=15,
    )
