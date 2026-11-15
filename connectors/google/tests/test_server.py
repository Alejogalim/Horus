from __future__ import annotations

import os
import sys
import tempfile
import unittest
from pathlib import Path

SESSION = Path(tempfile.mkdtemp(prefix="horus-google-test-"))
os.environ["GOOGLE_FIXTURES"] = "1"
os.environ["HORUS_GOOGLE_SESSION_DIR"] = str(SESSION)

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from google_connector import server  # noqa: E402


class GoogleServerTests(unittest.IsolatedAsyncioTestCase):
    async def test_describe(self) -> None:
        about = await server._call("describe", {})
        self.assertEqual(about["id"], "google")
        self.assertEqual(about["contract_version"], 1)
        self.assertTrue(about["messages"])
        self.assertTrue(about["courses"])
        self.assertFalse(about["notifications"])

    async def test_configure_and_queries(self) -> None:
        self.assertEqual(await server._call("configure", {"settings": {"fixtures": "1"}, "secrets": {}}), {"ok": True})
        self.assertEqual(await server._call("check_auth", {}), {"ok": True})

        events = await server._call("list_events", {"from": "2026-11-15", "to": "2026-11-30"})
        self.assertEqual(len(events["events"]), 2)
        self.assertEqual(events["covered"], {"from": "2026-11-15", "to": "2026-11-30"})

        courses = await server._call("list_courses", {})
        self.assertEqual(len(courses["courses"]), 2)

        messages = await server._call(
            "list_messages", {"since": "2026-10-01T00:00:00+00:00", "refresh": True}
        )
        self.assertEqual(len(messages["messages"]), 2)

        status = await server._call("status", {})
        self.assertTrue(status["configured"])
        self.assertTrue(status["has_session"])

    async def test_unknown_tool(self) -> None:
        with self.assertRaises(ValueError):
            await server._call("shell", {})


if __name__ == "__main__":
    unittest.main()
