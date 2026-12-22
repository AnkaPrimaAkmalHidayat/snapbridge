"""Run with python tests/smoke.py path/to/snapbridge[.exe]. Loopback only."""

import http.client
import json
import queue
import random
import secrets
import struct
import subprocess
import sys
import threading
import unittest
import zlib
from pathlib import Path
from urllib.parse import urlsplit


def sample_png():
    """Deterministic RGB noise larger than the requested JPEG budget."""
    def chunk(tag, data):
        return (struct.pack(">I", len(data)) + tag + data
                + struct.pack(">I", zlib.crc32(tag + data)))

    rng = random.Random(42)
    header = struct.pack(">IIBBBBB", 400, 400, 8, 2, 0, 0, 0)
    pixels = b"".join(b"\x00" + rng.randbytes(1200) for _ in range(400))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


class SnapBridge(unittest.TestCase):
    def request(self, port, token, path, body=None, *, ok=True):
        method = "GET" if body is None else "POST"
        headers = {"Authorization": "Bearer " + token} if token else {}
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
        try:
            conn.request(method, path, body=body, headers=headers)
            response = conn.getresponse()
            data = response.read()
            self.assertEqual(200 <= response.status < 300, ok,
                             f"{method} {path} returned {response.status}")
            return data
        finally:
            conn.close()

    def setUp(self):
        self.proc = subprocess.Popen([binary, "--test-local"], stdout=subprocess.PIPE)
        self.addCleanup(self.shutdown)
        lines = queue.Queue()
        threading.Thread(target=lambda: lines.put(self.proc.stdout.readline()),
                         daemon=True).start()
        endpoints = json.loads(lines.get(timeout=15))
        desktop, mobile = (urlsplit(endpoints[k]) for k in ("desktop", "phone"))
        for url in (desktop, mobile):
            self.assertEqual((url.scheme, url.hostname), ("http", "127.0.0.1"))
            self.assertTrue(url.port and url.fragment)
        self.assertNotEqual(desktop.port, mobile.port)
        self.pc, self.admin = desktop.port, desktop.fragment
        self.phone, self.pair = mobile.port, mobile.fragment

    def shutdown(self):
        try:
            if hasattr(self, "admin"):
                self.request(self.pc, self.admin, "/quit", b"")
                self.assertEqual(self.proc.wait(timeout=5), 0)
        finally:
            if self.proc.poll() is None:
                self.proc.kill()
                self.proc.wait()
            self.proc.stdout.close()

    def state(self):
        return json.loads(self.request(self.pc, self.admin, "/state"))

    def claim(self):
        data = self.request(self.phone, self.pair, "/claim", b"")
        return json.loads(data)["token"]

    def test_pairing_and_revocation(self):
        self.assertFalse(self.state()["paired"])
        invalid = secrets.token_hex(24)
        self.request(self.pc, self.admin, "/auto/on", b"", ok=False)
        self.request(self.pc, None, "/state", ok=False)
        self.request(self.phone, invalid, "/claim", b"", ok=False)
        self.request(self.phone, self.pair, "/text", b"early", ok=False)
        token = self.claim()
        self.assertTrue(token and token not in (self.admin, self.pair))
        self.assertTrue(self.state()["paired"])
        self.assertFalse(self.state()["autoPhoto"])
        self.request(self.pc, token, "/auto/on", b"", ok=False)
        self.request(self.pc, self.admin, "/auto/on", b"")
        self.assertTrue(self.state()["autoPhoto"])
        self.request(self.phone, self.pair, "/claim", b"", ok=False)
        self.request(self.phone, self.admin, "/state", ok=False)
        self.request(self.pc, token, "/state", ok=False)
        self.request(self.pc, token, "/text", b"wrong port", ok=False)
        self.request(self.phone, invalid, "/text", b"invalid", ok=False)
        self.assertEqual(self.state()["items"], [])
        self.request(self.pc, self.admin, "/stop", b"")
        self.assertFalse(self.state()["paired"])
        self.assertFalse(self.state()["autoPhoto"])
        try:
            self.request(self.phone, token, "/text", b"late", ok=False)
        except (ConnectionRefusedError, ConnectionResetError, http.client.RemoteDisconnected):
            pass  # Closing the phone listener also revokes the upload capability.
        self.assertEqual(self.state()["items"], [])

    def test_transfer_and_removal(self):
        token = self.claim()
        text = "Halo, dunia! 🌿\n<teks>".encode()
        self.request(self.phone, token, "/text", text)
        self.request(self.phone, token, "/photo?kb=100", b"invalid", ok=False)
        self.assertEqual(len(self.state()["items"]), 1)
        self.request(self.phone, token, "/photo?kb=100", sample_png())
        items = self.state()["items"]
        self.assertCountEqual([x["kind"] for x in items], ["text", "photo"])
        for item in items:
            path = "/item/" + item["id"]
            self.request(self.pc, token, path, ok=False)
            data = self.request(self.pc, self.admin, path)
            self.assertEqual(len(data), item["size"])
            if item["kind"] == "photo":
                self.assertTrue(data.startswith(b"\xff\xd8") and data.endswith(b"\xff\xd9"))
                self.assertLessEqual(len(data), 100_000)
            else:
                self.assertEqual(data, text)
            self.request(self.pc, self.admin, "/remove/" + item["id"], b"")
            self.request(self.pc, self.admin, path, ok=False)
        self.assertEqual(self.state()["items"], [])


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    binary = Path(sys.argv.pop()).resolve(strict=True)
    unittest.main(verbosity=2)
