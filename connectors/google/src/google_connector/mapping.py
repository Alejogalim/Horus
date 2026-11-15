"""Turn Gmail and Classroom DOM into the Horus connector contract shapes."""

from __future__ import annotations

import re
from datetime import date, datetime, time, timedelta
from typing import Any, Iterable
from zoneinfo import ZoneInfo

from bs4 import BeautifulSoup, Tag

TZ = ZoneInfo("Europe/Stockholm")
CLASSROOM = "https://classroom.google.com"
MAIL = "https://mail.google.com"

_MONTHS = {
    "jan": 1,
    "feb": 2,
    "mar": 3,
    "apr": 4,
    "may": 5,
    "jun": 6,
    "jul": 7,
    "aug": 8,
    "sep": 9,
    "oct": 10,
    "nov": 11,
    "dec": 12,
}
_ASSIGNMENT = re.compile(r"/c/([A-Za-z0-9_-]+)/a/([A-Za-z0-9_-]+)")


def _text(tag: Tag | None) -> str:
    if tag is None:
        return ""
    return " ".join(tag.get_text(" ", strip=True).split())


def _iso(value: datetime) -> str:
    return value.astimezone(TZ).isoformat(timespec="seconds")


def _date_text(value: date) -> str:
    return value.isoformat()


def _parse_clock(text: str) -> time | None:
    match = re.search(r"(\d{1,2}):(\d{2})\s*([AP]M)", text, re.IGNORECASE)
    if not match:
        return None
    hour = int(match.group(1)) % 12
    if match.group(3).upper() == "PM":
        hour += 12
    return time(hour, int(match.group(2)))


def _parse_absolute_date(
    text: str,
    now: datetime,
    direction: str = "future",
) -> tuple[date, time | None] | None:
    stamp = text.strip()
    if not stamp:
        return None
    try:
        parsed = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
        if parsed.tzinfo is None:
            parsed = parsed.replace(tzinfo=TZ)
        parsed = parsed.astimezone(TZ)
        clock = parsed.time().replace(tzinfo=None)
        all_day = clock == time(0, 0)
        return parsed.date(), None if all_day else clock
    except ValueError:
        pass

    clock = _parse_clock(stamp)
    lower = stamp.lower()
    if re.search(r"\btoday\b", lower):
        return now.date(), clock
    if re.search(r"\btomorrow\b", lower):
        return now.date() + timedelta(days=1), clock
    if re.search(r"\byesterday\b", lower):
        return now.date() - timedelta(days=1), clock

    numeric = re.search(r"\b(\d{1,2})/(\d{1,2})/(\d{2,4})\b", stamp)
    if numeric:
        month, day = int(numeric.group(1)), int(numeric.group(2))
        year = int(numeric.group(3))
        if year < 100:
            year += 2000
        try:
            return date(year, month, day), clock
        except ValueError:
            return None

    named = re.search(r"\b([A-Za-z]{3})[a-z]*\s+(\d{1,2})(?:,\s*(\d{4}))?\b", stamp)
    if named and named.group(1).lower() in _MONTHS:
        month = _MONTHS[named.group(1).lower()]
        day = int(named.group(2))
        year = int(named.group(3)) if named.group(3) else now.year
        try:
            candidate = date(year, month, day)
        except ValueError:
            return None
        if not named.group(3):
            if direction == "past" and candidate > now.date() + timedelta(days=2):
                candidate = date(year - 1, month, day)
            elif direction == "future" and candidate < now.date() - timedelta(days=30):
                candidate = date(year + 1, month, day)
        return candidate, clock

    return None


def _parse_gmail_date(text: str, now: datetime) -> datetime | None:
    text = text.replace("\u202f", " ").replace("\u00a0", " ").replace("\u2009", " ")
    stamp = " ".join(text.split())
    if not stamp:
        return None
    for pattern in ("%a, %b %d, %Y, %I:%M %p", "%a, %d %b %Y, %H:%M"):
        try:
            parsed = datetime.strptime(stamp, pattern)
            return parsed.replace(tzinfo=TZ)
        except ValueError:
            continue

    clock = _parse_clock(stamp)
    if clock is not None and not re.search(r"\d{1,2}/\d{1,2}/\d{2,4}", stamp):
        named = re.search(r"\b([A-Za-z]{3})[a-z]*\s+(\d{1,2})\b", stamp)
        if named and named.group(1).lower() in _MONTHS:
            month = _MONTHS[named.group(1).lower()]
            day = int(named.group(2))
            year = now.year
            try:
                candidate = date(year, month, day)
            except ValueError:
                return None
            if candidate > now.date() + timedelta(days=2):
                candidate = date(year - 1, month, day)
            return datetime.combine(candidate, clock, tzinfo=TZ)
        return datetime.combine(now.date(), clock, tzinfo=TZ)

    parsed = _parse_absolute_date(stamp, now, direction="past")
    if parsed is None:
        return None
    day, clock = parsed
    return datetime.combine(day, clock or time(0, 0), tzinfo=TZ)


def _gmail_thread_id(row: Tag) -> str | None:
    legacy_tag = row.select_one("[data-legacy-thread-id]")
    if legacy_tag is not None:
        legacy = legacy_tag.get("data-legacy-thread-id")
        if isinstance(legacy, str) and legacy.strip():
            return legacy.strip()
    legacy = row.get("data-legacy-thread-id")
    if isinstance(legacy, str) and legacy.strip():
        return legacy.strip()
    row_id = row.get("id")
    if isinstance(row_id, str) and re.fullmatch(r":[0-9a-f]{6,}", row_id):
        return row_id[1:]
    for link in row.select("a[href]"):
        href = link.get("href")
        if not isinstance(href, str):
            continue
        match = re.search(r"#(?:inbox|all|label/[^/]+|search/[^/]+)/([0-9a-f]{6,})", href)
        if match:
            return match.group(1)
    return None


def messages_from_gmail(
    html: str,
    account_index: int = 0,
    now: datetime | None = None,
) -> list[dict[str, Any]]:
    now = now or datetime.now(TZ)
    soup = BeautifulSoup(html, "html.parser")
    messages: list[dict[str, Any]] = []
    seen: set[str] = set()
    for row in soup.select("tr.zA"):
        thread_id = _gmail_thread_id(row)
        if not thread_id or thread_id in seen:
            continue
        seen.add(thread_id)
        sender_tag = (
            row.select_one("span.zF[email]")
            or row.select_one("span.yP[email]")
            or row.select_one("span.zF")
            or row.select_one("span.yP")
        )
        sender = _text(sender_tag)
        if not sender and sender_tag is not None:
            sender = str(sender_tag.get("email") or "")
        subject = _text(row.select_one("span.bqe") or row.select_one("span.bog"))
        snippet = _text(row.select_one("span.y2"))
        date_tag = row.select_one("span.xW span[title]") or row.select_one("span[title]")
        date_text = ""
        if date_tag is not None:
            date_text = str(date_tag.get("title") or "") or _text(date_tag)
        if not date_text:
            date_text = _text(row.select_one("td.xW") or row.select_one("span.xW"))
        sent_at = _parse_gmail_date(date_text, now)
        if sent_at is None:
            continue
        message: dict[str, Any] = {
            "external_id": thread_id,
            "thread_id": thread_id,
            "sent_at": _iso(sent_at),
            "url": f"{MAIL}/mail/u/{account_index}/#inbox/{thread_id}",
            "unread": "zE" in (row.get("class") or []),
            "has_attachments": row.select_one(
                ".brb, [aria-label*='ttachment'], [title*='ttachment']"
            )
            is not None,
        }
        if sender:
            message["sender"] = sender
        if subject:
            message["subject"] = subject
        if snippet:
            message["body"] = snippet
        messages.append(message)
    return messages


def _exact_course(link: Tag) -> str | None:
    href = link.get("href")
    if not isinstance(href, str):
        return None
    match = re.fullmatch(r"(?:/u/\d+)?/c/([A-Za-z0-9_-]+)", href)
    return match.group(1) if match else None


def _course_name(card: Tag, link: Tag | None) -> str:
    for tag in (card, link):
        if tag is None:
            continue
        heading = tag.select_one("h1, h2, h3, [role='heading']")
        text = _text(heading) or _text(tag)
        if text:
            return text
    return ""


def courses_from_classroom(html: str, account_index: int = 0) -> list[dict[str, Any]]:
    soup = BeautifulSoup(html, "html.parser")
    courses: dict[str, dict[str, Any]] = {}
    for link in soup.select("a[href]"):
        course_id = _exact_course(link)
        if course_id is None:
            continue
        name = str(link.get("aria-label") or "").strip() or _course_name(link, link)
        if not name:
            continue
        courses.setdefault(
            course_id,
            {
                "external_id": course_id,
                "name": name,
                "url": f"{CLASSROOM}/u/{account_index}/c/{course_id}",
            },
        )
    if courses:
        return list(courses.values())

    # Older layouts expose numeric cards but no course anchors.
    for card in soup.select("[data-course-id]"):
        course_id = str(card.get("data-course-id") or "").strip()
        if not course_id.isdigit():
            continue
        name = _course_name(card, None)
        if not name:
            continue
        courses.setdefault(
            course_id,
            {
                "external_id": course_id,
                "name": name,
                "url": f"{CLASSROOM}/u/{account_index}/c/{course_id}",
            },
        )
    return list(courses.values())


def _due_text(container: Tag) -> str:
    relative = container.select_one("p.oPfDcb")
    if relative is not None:
        text = _text(relative)
        if text:
            return text
    for tag in container.select("[data-due-date], [data-due], [data-datetime], time[datetime]"):
        for key in ("data-due-date", "data-due", "data-datetime", "datetime", "title"):
            value = tag.get(key) if hasattr(tag, "get") else None
            if isinstance(value, str) and value.strip():
                return value.strip()
        text = _text(tag)
        if text:
            return text
    text = _text(container)
    match = re.search(r"(?i)\b(?:due|hạn|deadline)\b[^|]{0,80}", text)
    return match.group(0) if match else ""


def _container(link: Tag) -> Tag:
    node: Tag | None = link
    for _ in range(6):
        if node is None:
            break
        if node is not link and _assignment_count(node) > 1:
            break
        if _due_text(node):
            return node
        parent = node.parent
        node = parent if isinstance(parent, Tag) else None
    return link


def _assignment_count(tag: Tag) -> int:
    count = 0
    for link in tag.select("a[href]"):
        href = link.get("href")
        if isinstance(href, str) and _ASSIGNMENT.search(href):
            count += 1
    return count


def _assignment_parts(link: Tag, container: Tag) -> tuple[str, str]:
    block = link.select_one("div.y9bEQb")
    if block is not None:
        paragraphs = block.select("p")
        title = _text(paragraphs[0]) if paragraphs else ""
        course = _text(paragraphs[1]) if len(paragraphs) > 1 else ""
        if title:
            return title, course
    for tag in (link, container):
        heading = tag.select_one("h1, h2, h3, [role='heading']")
        text = _text(heading)
        if text:
            return text, ""
    text = _text(link)
    due = _due_text(link)
    if due and text.endswith(due):
        text = text[: -len(due)].strip(" ,")
    return text, ""


def events_from_classroom(
    html: str,
    courses: Iterable[dict[str, Any]] = (),
    from_date: str | None = None,
    to_date: str | None = None,
    account_index: int = 0,
    now: datetime | None = None,
) -> list[dict[str, Any]]:
    now = now or datetime.now(TZ)
    names = {str(course["external_id"]): str(course["name"]) for course in courses}
    soup = BeautifulSoup(html, "html.parser")
    events: list[dict[str, Any]] = []
    seen: set[str] = set()
    for link in soup.select("a[href]"):
        href = link.get("href")
        if not isinstance(href, str):
            continue
        match = _ASSIGNMENT.search(href)
        if not match:
            continue
        course_id, assignment_id = match.group(1), match.group(2)
        external_id = f"{course_id}:{assignment_id}"
        if external_id in seen:
            continue
        seen.add(external_id)
        container = _container(link)
        due = _due_text(container)
        parsed = _parse_absolute_date(due, now)
        if parsed is None:
            continue
        day, clock = parsed
        if from_date and day.isoformat() < from_date:
            continue
        if to_date and day.isoformat() > to_date:
            continue
        title, embedded_course = _assignment_parts(link, container)
        if not title:
            continue
        course_name = embedded_course or names.get(course_id, "")
        event: dict[str, Any] = {
            "external_id": external_id,
            "title": f"{course_name}: {title}" if course_name else title,
            "all_day": clock is None,
            "start": _date_text(day) if clock is None else _iso(datetime.combine(day, clock, tzinfo=TZ)),
            "kind": "deadline",
            "url": f"{CLASSROOM}/u/{account_index}/c/{course_id}/a/{assignment_id}",
        }
        if course_name:
            event["description"] = course_name
        events.append(event)
    events.sort(key=lambda item: (item["start"], item["external_id"]))
    return events
