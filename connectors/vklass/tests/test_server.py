import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from vklass import server  # noqa: E402


class ListEventsTests(unittest.IsolatedAsyncioTestCase):
    async def test_requests_the_window_in_short_chunks(self):
        calls = []

        async def signed_in():
            return None, False

        async def fullcalendar(_context, _school_id, start, end):
            calls.append((start, end))
            return []

        with (
            patch.object(server, "fixtures_enabled", False),
            patch.object(server, "_signed_in_context", signed_in),
            patch.object(server.api, "fullcalendar", fullcalendar),
        ):
            result = await server._list_events({"from": "2026-11-01", "to": "2026-12-31"})

        self.assertEqual(len(calls), 3)
        self.assertEqual(calls[0][0], "2026-11-01T00:00:00+01:00")
        self.assertEqual(calls[0][1], "2026-11-28T23:59:59+01:00")
        self.assertEqual(calls[-1][1], "2026-12-31T23:59:59+01:00")
        self.assertEqual(result["covered"], {"from": "2026-11-01", "to": "2026-12-31"})
        self.assertEqual(result["events"], [])


if __name__ == "__main__":
    unittest.main()
