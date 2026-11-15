import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from vklass import mapping  # noqa: E402
from vklass.api import decode_html  # noqa: E402

FIXTURES = Path(__file__).resolve().parents[1] / "fixtures"


class MappingTests(unittest.TestCase):
    def test_timed_event_uses_stockholm_offset(self):
        events = mapping.events_from_fullcalendar(
            [
                {
                    "id": "a",
                    "title": "Chemistry SL",
                    "start": "2026-11-13 08:00",
                    "end": "2026-11-13 10:00",
                    "eventTypeLabel": "Lesson",
                    "location": "507",
                    "detailUrl": "/Calendar/Lecture/1",
                }
            ]
        )
        self.assertEqual(len(events), 1)
        self.assertEqual(events[0]["start"], "2026-11-13T08:00:00+01:00")
        self.assertEqual(events[0]["end"], "2026-11-13T10:00:00+01:00")
        self.assertEqual(events[0]["kind"], "class")
        self.assertEqual(events[0]["url"], "https://app.vklass.se/Calendar/Lecture/1")

    def test_summer_time_uses_the_right_offset(self):
        events = mapping.events_from_fullcalendar(
            [{"id": "s", "title": "Lesson", "start": "2026-07-01 08:00", "end": "2026-07-01 09:00"}]
        )
        self.assertEqual(events[0]["start"], "2026-07-01T08:00:00+02:00")

    def test_all_day_event_keeps_dates(self):
        events = mapping.events_from_fullcalendar(
            [
                {
                    "id": "d",
                    "title": "TOK essay draft",
                    "start": "2026-11-20",
                    "end": "2026-11-21",
                    "allDay": True,
                    "eventTypeLabel": "Assignment",
                }
            ]
        )
        self.assertTrue(events[0]["all_day"])
        self.assertEqual(events[0]["start"], "2026-11-20")
        self.assertEqual(events[0]["end"], "2026-11-21")
        self.assertEqual(events[0]["kind"], "deadline")

    def test_cancelled_and_exam_are_preserved(self):
        events = mapping.events_from_fullcalendar(
            [
                {
                    "id": "e",
                    "title": "Mathematics AA HL test",
                    "start": "2026-11-18 13:00",
                    "end": "2026-11-18 15:00",
                    "eventTypeLabel": "Lesson",
                    "cancelled": True,
                }
            ]
        )
        self.assertTrue(events[0]["cancelled"])
        self.assertEqual(events[0]["kind"], "exam")

    def test_duplicate_ids_are_dropped(self):
        item = {"id": "x", "title": "Lesson", "start": "2026-11-13 08:00", "end": "2026-11-13 09:00"}
        self.assertEqual(len(mapping.events_from_fullcalendar([item, item])), 1)

    def test_item_without_start_is_skipped(self):
        self.assertIsNone(mapping.event_from_item({"id": "x", "title": "Lesson"}))

    def test_fixture_is_contract_shaped(self):
        events = json.loads((FIXTURES / "events.json").read_text(encoding="utf-8"))
        for event in events:
            self.assertIsInstance(event["external_id"], str)
            self.assertIsInstance(event["title"], str)
            self.assertIsInstance(event["all_day"], bool)
            self.assertIn(event["kind"], {"class", "exam", "deadline", "other"})

    def test_vklass_html_is_decoded_as_windows_1252(self):
        body = "Inställd – 09:15".encode("cp1252")
        self.assertEqual(decode_html(body), "Inställd – 09:15")
        self.assertEqual(decode_html("Inställd".encode("utf-8")), "Inställd")

    def test_notifications_parse_title_body_time_and_link(self):
        html = (FIXTURES / "notifications.html").read_text(encoding="utf-8")
        notifications = mapping.notifications_from_html(html)
        self.assertEqual(len(notifications), 2)
        first = notifications[0]
        self.assertEqual(first["title"], "Cancelled lesson")
        self.assertEqual(first["posted_at"], "2026-11-10T07:51:00+01:00")
        self.assertIn("has been cancelled", first["body"])
        self.assertTrue(first["external_id"].startswith("note-"))
        self.assertEqual(first["url"], "https://app.vklass.se/Groups/Detail/Course/111")


    def test_courses_are_filtered_from_group_cards(self):
        data = {
            "groups": {
                "cards": [
                    {"color": "course-group", "header": "Chemistry SL", "url": "/Groups/Detail/Course/2"},
                    {"color": "class", "header": "IB24B", "url": "/Groups/Detail/Class/1"},
                    {"color": "course-group", "header": "Business Management SL", "url": "/Groups/Detail/Course/1"},
                    {"color": "course-group", "header": "Chemistry SL", "url": "/Groups/Detail/Course/2"},
                ]
            }
        }
        html = (
            "enhanceServerHtml('groups-discover-current', 'views/groups/discover/discover-current', '"
            + json.dumps(data)
            + "', 'groupsDiscoverCurrentClientModel', '', null)"
        )
        parsed = mapping.courses_payload_from_html(html)
        self.assertIsNotNone(parsed)
        courses = mapping.courses_from_payload(parsed)
        self.assertEqual([course["name"] for course in courses], ["Business Management SL", "Chemistry SL"])
        self.assertEqual(courses[0]["external_id"], "1")
        self.assertEqual(courses[0]["url"], "https://app.vklass.se/Groups/Detail/Course/1")

    def test_course_fixture_is_contract_shaped(self):
        courses = json.loads((FIXTURES / "courses.json").read_text(encoding="utf-8"))
        self.assertEqual(len(courses), 2)
        for course in courses:
            self.assertIsInstance(course["external_id"], str)
            self.assertIsInstance(course["name"], str)
            self.assertTrue(course["url"].startswith("https://app.vklass.se/"))

    def test_messages_are_threads_with_stable_ids(self):
        data = json.loads((FIXTURES / "messages.json").read_text(encoding="utf-8"))
        messages = mapping.messages_from_payload(data)
        self.assertEqual(len(messages), 2)
        self.assertEqual(messages[0]["external_id"], "1001")
        self.assertEqual(messages[0]["thread_id"], "1001")
        self.assertEqual(messages[0]["sent_at"], "2026-11-13T14:03:00+01:00")
        self.assertTrue(messages[0]["unread"])
        self.assertTrue(messages[1]["has_attachments"])
        self.assertEqual(
            messages[0]["url"],
            "https://app.vklass.se/Communication/Messenger/Thread?id=1001",
        )

    def test_messages_payload_is_read_from_embedded_server_json(self):
        data = json.loads((FIXTURES / "messages.json").read_text(encoding="utf-8"))
        html = (
            "enhanceServerHtml('messenger-messages', 'common/views', '"
            + json.dumps(data)
            + "', 'messengerMessagesClientModel', '', null)"
        )
        parsed = mapping.messages_payload_from_html(html)
        self.assertIsNotNone(parsed)
        self.assertEqual(parsed["nextPageToken"], "30")
        self.assertEqual(len(mapping.messages_from_payload(parsed)), 2)


if __name__ == "__main__":
    unittest.main()
