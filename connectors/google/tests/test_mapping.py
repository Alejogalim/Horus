from __future__ import annotations

import sys
import unittest
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from google_connector import mapping  # noqa: E402

FIXTURES = Path(__file__).resolve().parents[1] / "fixtures"
TZ = ZoneInfo("Europe/Stockholm")


def fixture(name: str) -> str:
    return (FIXTURES / name).read_text(encoding="utf-8")


class GmailMappingTests(unittest.TestCase):
    def test_maps_rows_and_metadata(self) -> None:
        messages = mapping.messages_from_gmail(
            fixture("gmail_inbox.html"),
            account_index=2,
            now=datetime(2026, 11, 15, 12, 0, tzinfo=TZ),
        )
        self.assertEqual(len(messages), 2)
        first = messages[0]
        self.assertEqual(first["external_id"], "18f0a1b2c3d4e5f6")
        self.assertEqual(first["thread_id"], "18f0a1b2c3d4e5f6")
        self.assertEqual(first["sender"], "Teacher Name")
        self.assertEqual(first["subject"], "Assignment reminder")
        self.assertEqual(first["body"], "Please submit the lab report before Friday.")
        self.assertEqual(first["sent_at"], "2026-11-14T10:42:00+01:00")
        self.assertTrue(first["unread"])
        self.assertTrue(first["has_attachments"])
        self.assertEqual(
            first["url"],
            "https://mail.google.com/mail/u/2/#inbox/18f0a1b2c3d4e5f6",
        )
        second = messages[1]
        self.assertFalse(second["unread"])
        self.assertFalse(second["has_attachments"])

    def test_relative_date_falls_back_to_today(self) -> None:
        html = (
            '<table><tr class="zA" id=":abcdef12">'
            '<td class="xW"><span>10:42 AM</span></td>'
            '<td><span class="yP" email="a@example.edu">A</span>'
            '<span class="bog">S</span></td></tr></table>'
        )
        messages = mapping.messages_from_gmail(
            html,
            now=datetime(2026, 11, 15, 12, 0, tzinfo=TZ),
        )
        self.assertEqual(messages[0]["sent_at"], "2026-11-15T10:42:00+01:00")

    def test_current_gmail_row_layout(self) -> None:
        html = (
            '<table><tr class="zA zE" id=":1m">'
            '<td class="xW"><span title="Sun, Nov 15, 2026, 4:16\u202fPM">4:16 PM</span></td>'
            '<td><span class="bA4"><span class="zF" email="teacher@example.edu">Teacher</span></span>'
            '<span class="bqe" data-legacy-thread-id="1a1dfc806103af29">'
            '<span class="bog">Subject</span></span>'
            '<span class="y2">Snippet</span></td></tr></table>'
        )
        messages = mapping.messages_from_gmail(
            html,
            now=datetime(2026, 11, 15, 12, 0, tzinfo=TZ),
        )
        self.assertEqual(len(messages), 1)
        message = messages[0]
        self.assertEqual(message["external_id"], "1a1dfc806103af29")
        self.assertEqual(message["sender"], "Teacher")
        self.assertEqual(message["subject"], "Subject")
        self.assertEqual(message["sent_at"], "2026-11-15T16:16:00+01:00")


class ClassroomMappingTests(unittest.TestCase):
    def test_courses(self) -> None:
        courses = mapping.courses_from_classroom(
            fixture("classroom_courses.html"), account_index=1
        )
        self.assertEqual(
            courses,
            [
                {
                    "external_id": "101",
                    "name": "Biology 2",
                    "url": "https://classroom.google.com/u/1/c/101",
                },
                {
                    "external_id": "102",
                    "name": "History",
                    "url": "https://classroom.google.com/u/1/c/102",
                },
            ],
        )

    def test_deadlines_are_filtered_by_window(self) -> None:
        courses = mapping.courses_from_classroom(fixture("classroom_courses.html"))
        events = mapping.events_from_classroom(
            fixture("classroom_deadlines.html"),
            courses,
            from_date="2026-11-15",
            to_date="2026-11-30",
            account_index=0,
            now=datetime(2026, 11, 15, 12, 0, tzinfo=TZ),
        )
        self.assertEqual(len(events), 2)
        first, second = events
        self.assertEqual(first["external_id"], "101:9001")
        self.assertEqual(first["title"], "Biology 2: Lab report")
        self.assertEqual(first["kind"], "deadline")
        self.assertFalse(first["all_day"])
        self.assertEqual(first["start"], "2026-11-20T23:59:00+01:00")
        self.assertEqual(first["description"], "Biology 2")
        self.assertEqual(
            first["url"],
            "https://classroom.google.com/u/0/c/101/a/9001",
        )
        self.assertEqual(second["external_id"], "102:9002")
        self.assertTrue(second["all_day"])
        self.assertEqual(second["start"], "2026-11-25")

    def test_current_classroom_todo_layout(self) -> None:
        html = (
            '<main>'
            '<a class="nUg0Te" href="/u/0/c/MjE2MTIxMzgxMjFa/a/MTYyODA0Mjg2ODU2/details">'
            '<div class="gmNu1d"><div class="il4hc"><div class="gmNu1d">'
            '<div class="y9bEQb"><p>Lab report</p><p>Biology 2</p></div>'
            '<div><p class="VjRxGc oPfDcb tGZ0W pOf0gc">Tomorrow, 3:20 PM</p></div>'
            '</div></div></div></a>'
            '<a class="nUg0Te" href="/u/0/c/NzA0NzY4NjQyNDY1/a/MjMwMzczNDQ2NzJa/details">'
            '<div class="gmNu1d"><div class="il4hc"><div class="gmNu1d">'
            '<div class="y9bEQb"><p>Old quiz</p><p>History</p></div>'
            '<p class="tWeh6 iiWxqc">Posted Sunday, Jan 19, 2025</p>'
            '</div></div></div></a>'
            '</main>'
        )
        events = mapping.events_from_classroom(
            html,
            (),
            from_date="2026-11-15",
            to_date="2026-11-30",
            account_index=0,
            now=datetime(2026, 11, 15, 12, 0, tzinfo=TZ),
        )
        self.assertEqual(len(events), 1)
        event = events[0]
        self.assertEqual(event["external_id"], "MjE2MTIxMzgxMjFa:MTYyODA0Mjg2ODU2")
        self.assertEqual(event["title"], "Biology 2: Lab report")
        self.assertEqual(event["description"], "Biology 2")
        self.assertEqual(event["start"], "2026-11-16T15:20:00+01:00")
        self.assertFalse(event["all_day"])


if __name__ == "__main__":
    unittest.main()
