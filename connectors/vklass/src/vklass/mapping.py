"""Turn Vklass payloads into the Horus connector contract shapes."""

from __future__ import annotations

import ast
import hashlib
import html
import json
import re
from datetime import date, datetime, timedelta
from html.parser import HTMLParser
from typing import Any
from zoneinfo import ZoneInfo

APP = "https://app.vklass.se"
TZ = ZoneInfo("Europe/Stockholm")

_EXAM = re.compile(r"\b(prov|test|exam|tenta|examination)\b", re.IGNORECASE)
_DEADLINE = re.compile(r"\b(inlämning|läxa|deadline|uppgift|homework|assignment)\b", re.IGNORECASE)


def _parse_local(value: str) -> datetime:
    text = value.strip()
    if "T" in text:
        parsed = datetime.fromisoformat(text)
    else:
        parsed = datetime.strptime(text, "%Y-%m-%d %H:%M")
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=TZ)
    return parsed.astimezone(TZ)


def _iso(value: datetime) -> str:
    return value.isoformat(timespec="seconds")


def _date_text(value: Any) -> str | None:
    if not isinstance(value, str) or not value.strip():
        return None
    return value.strip()[:10]


def _kind(title: str, label: str, text: str) -> str:
    haystack = f"{title} {label} {text}"
    if _EXAM.search(haystack):
        return "exam"
    if _DEADLINE.search(haystack):
        return "deadline"
    if "lesson" in label.lower() or "lektion" in label.lower():
        return "class"
    return "other"


def event_from_item(item: dict[str, Any]) -> dict[str, Any] | None:
    start_raw = item.get("start")
    if not isinstance(start_raw, str) or not start_raw.strip():
        return None
    external_id = item.get("id") or item.get("lectureId")
    if external_id is None:
        return None
    external_id = str(external_id)

    title = str(item.get("title") or item.get("text") or "Vklass").strip()
    label = str(item.get("eventTypeLabel") or "")
    all_day = bool(item.get("allDay"))
    cancelled = bool(item.get("cancelled"))

    if all_day:
        start = _date_text(start_raw)
        if start is None:
            return None
        end_raw = _date_text(item.get("end"))
        if end_raw is None:
            end = (date.fromisoformat(start) + timedelta(days=1)).isoformat()
        else:
            end = end_raw
    else:
        start_dt = _parse_local(start_raw)
        start = _iso(start_dt)
        end_raw = item.get("end")
        if isinstance(end_raw, str) and end_raw.strip():
            end = _iso(_parse_local(end_raw))
        else:
            end = _iso(start_dt + timedelta(hours=1))

    description_parts = [
        str(part).strip()
        for part in (item.get("text"), item.get("context"), item.get("alertText"))
        if part and str(part).strip() and str(part).strip() != title
    ]
    detail = item.get("detailUrl")
    url = f"{APP}{detail}" if isinstance(detail, str) and detail.startswith("/") else None

    event: dict[str, Any] = {
        "external_id": external_id,
        "title": title,
        "all_day": all_day,
        "start": start,
        "end": end,
        "kind": _kind(title, label, " ".join(description_parts)),
        "cancelled": cancelled,
    }
    location = item.get("location")
    if isinstance(location, str) and location.strip():
        event["location"] = location.strip()
    if description_parts:
        event["description"] = "\n".join(description_parts)
    if url:
        event["url"] = url
    return event


def events_from_fullcalendar(items: list[dict[str, Any]]) -> list[dict[str, Any]]:
    events: list[dict[str, Any]] = []
    seen: set[str] = set()
    for item in items:
        if not isinstance(item, dict):
            continue
        event = event_from_item(item)
        if event is None or event["external_id"] in seen:
            continue
        seen.add(event["external_id"])
        events.append(event)
    events.sort(key=lambda e: (e["start"], e["external_id"]))
    return events


_MONTHS = {
    name.lower(): index
    for index, name in enumerate(
        [
            "",
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ]
    )
    if name
}


def _app_url(value: Any) -> str | None:
    if not isinstance(value, str) or not value.strip():
        return None
    value = value.strip()
    if value.startswith("/"):
        return APP + value
    if value.startswith("https://app.vklass.se/"):
        return value
    return None


def _notification_time(value: str) -> str | None:
    text = " ".join(value.split())
    match = re.match(r"^(\d{1,2})\s+([A-Za-z]+)(?:\s+(\d{4}))?\s+(\d{1,2}):(\d{2})$", text)
    if not match:
        return None
    day, month_name, year_text, hour, minute = match.groups()
    month = _MONTHS.get(month_name.lower())
    if month is None:
        return None
    now = datetime.now(TZ)
    year = int(year_text) if year_text else now.year
    try:
        parsed = datetime(year, month, int(day), int(hour), int(minute), tzinfo=TZ)
    except ValueError:
        return None
    if year_text is None and parsed > now + timedelta(days=1):
        parsed = parsed.replace(year=year - 1)
    return _iso(parsed)


def _js_string(value: str) -> str:
    """Decode the single-quoted JS string Vklass puts in innerhtml.one-time."""
    match = re.match(r"\s*'((?:[^'\\]|\\.)*)'", value)
    raw = match.group(1) if match else value
    try:
        decoded = ast.literal_eval("'" + raw + "'")
    except (SyntaxError, ValueError):
        decoded = raw.replace("\\'", "'")
    return html.unescape(str(decoded))


class _NotificationParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.items: list[dict[str, Any]] = []
        self.current: dict[str, Any] | None = None
        self._in_title = False
        self._title: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = {key: value or "" for key, value in attrs}
        classes = set(values.get("class", "").split())
        if tag == "li" and "vk-notification" in classes:
            self.current = {"title": "", "time": "", "content": "", "url": None}
            self._title = []
            return
        if self.current is None:
            return
        if tag == "h2":
            self._in_title = True
        elif tag == "span" and "time-text" in classes:
            self.current["time"] = values.get("title", "")
        elif tag == "div" and "content" in classes:
            self.current["content"] = values.get("innerhtml.one-time", "")

    def handle_endtag(self, tag: str) -> None:
        if self.current is None:
            return
        if tag == "h2":
            self._in_title = False
            self.current["title"] = " ".join("".join(self._title).split())
        elif tag == "li":
            self.items.append(self.current)
            self.current = None
            self._in_title = False

    def handle_data(self, data: str) -> None:
        if self.current is not None and self._in_title:
            self._title.append(data)


class _TextParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.parts: list[str] = []
        self.hrefs: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        if tag == "a":
            href = next((value for key, value in attrs if key == "href" and value), None)
            if href:
                self.hrefs.append(href)
        elif tag in {"p", "br", "div", "li"}:
            self.parts.append("\n")

    def handle_data(self, data: str) -> None:
        self.parts.append(data)


def _content_text(value: str) -> tuple[str, str | None]:
    decoded = _js_string(value)
    parser = _TextParser()
    parser.feed(decoded)
    text = "\n".join(
        line.strip() for line in "".join(parser.parts).splitlines() if line.strip()
    )
    url = next((_app_url(href) for href in parser.hrefs if _app_url(href)), None)
    return text, url


def notifications_from_html(value: str) -> list[dict[str, Any]]:
    parser = _NotificationParser()
    parser.feed(value)
    notifications: list[dict[str, Any]] = []
    seen: set[str] = set()
    for item in parser.items:
        title = item["title"].strip()
        posted_at = _notification_time(item["time"])
        if not title or posted_at is None:
            continue
        body, url = _content_text(item["content"])
        fingerprint = "\n".join([title, posted_at, body, url or ""])
        external_id = "note-" + hashlib.sha256(fingerprint.encode("utf-8")).hexdigest()[:32]
        if external_id in seen:
            continue
        seen.add(external_id)
        notification: dict[str, Any] = {
            "external_id": external_id,
            "title": title,
            "posted_at": posted_at,
        }
        if body:
            notification["body"] = body
        if url:
            notification["url"] = url
        notifications.append(notification)
    notifications.sort(key=lambda n: (n["posted_at"], n["external_id"]), reverse=True)
    return notifications


def notifications_next_offset(value: str) -> str | None:
    match = re.search(r'"nextPageToken":(\d+)', value)
    return match.group(1) if match else None


def messages_payload_from_html(value: str) -> dict[str, Any] | None:
    match = re.search(
        r"enhanceServerHtml\('messenger-messages'.*?'(\{.*?\})',\s*'messengerMessagesClientModel'",
        value,
        re.S,
    )
    if not match:
        return None
    raw = match.group(1)
    try:
        decoded = ast.literal_eval("'" + raw + "'")
        data = json.loads(decoded)
    except (SyntaxError, ValueError, json.JSONDecodeError):
        try:
            data = json.loads(raw.replace("\\'", "'"))
        except json.JSONDecodeError:
            return None
    return data if isinstance(data, dict) else None


def messages_from_payload(value: dict[str, Any]) -> list[dict[str, Any]]:
    threads = value.get("messageThreads")
    if not isinstance(threads, list):
        return []
    messages: list[dict[str, Any]] = []
    seen: set[str] = set()
    for thread in threads:
        if not isinstance(thread, dict):
            continue
        thread_id = thread.get("id")
        sent_raw = thread.get("sentDateTime")
        if thread_id is None or not isinstance(sent_raw, str) or not sent_raw.strip():
            continue
        external_id = str(thread_id)
        if external_id in seen:
            continue
        seen.add(external_id)
        sent_at = _iso(_parse_local(sent_raw))
        subject = str(thread.get("subject") or "").strip()
        sender = str(thread.get("sentByFullName") or "").strip()
        body = str(thread.get("text") or "").strip()
        message: dict[str, Any] = {
            "external_id": external_id,
            "thread_id": external_id,
            "sent_at": sent_at,
        }
        if sender:
            message["sender"] = sender
        if subject:
            message["subject"] = subject
        if body:
            message["body"] = body
        url = f"{APP}/Communication/Messenger/Thread?id={external_id}"
        message["url"] = url
        if isinstance(thread.get("unread"), bool):
            message["unread"] = thread["unread"]
        if isinstance(thread.get("hasAttachments"), bool):
            message["has_attachments"] = thread["hasAttachments"]
        messages.append(message)
    messages.sort(key=lambda m: (m["sent_at"], m["external_id"]), reverse=True)
    return messages



def courses_payload_from_html(value: str) -> dict[str, Any] | None:
    match = re.search(
        r"enhanceServerHtml\('groups-discover-current'.*?'(\{.*?\})',\s*'",
        value,
        re.S,
    )
    if not match:
        return None
    raw = match.group(1)
    try:
        decoded = ast.literal_eval("'" + raw + "'")
        data = json.loads(decoded)
    except (SyntaxError, ValueError, json.JSONDecodeError):
        try:
            data = json.loads(raw.replace("\\'", "'"))
        except json.JSONDecodeError:
            return None
    return data if isinstance(data, dict) else None


def courses_from_payload(value: dict[str, Any]) -> list[dict[str, Any]]:
    groups = value.get("groups")
    if not isinstance(groups, dict):
        return []
    cards = groups.get("cards")
    if not isinstance(cards, list):
        return []
    courses: list[dict[str, Any]] = []
    seen: set[str] = set()
    for card in cards:
        if not isinstance(card, dict) or card.get("color") != "course-group":
            continue
        url = _app_url(card.get("url"))
        name = str(card.get("header") or "").strip()
        if not url or not name:
            continue
        external_id = url.rstrip("/").rsplit("/", 1)[-1]
        if not external_id.isdigit() or external_id in seen:
            continue
        seen.add(external_id)
        courses.append({"external_id": external_id, "name": name, "url": url})
    courses.sort(key=lambda course: (course["name"].casefold(), course["external_id"]))
    return courses
