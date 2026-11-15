"""MCP tools exposed to Horus.

The contract lives in ../../CONTRACT.md. `describe`, `configure`, `check_auth`
and `list_events` are the required tools; `status`, `clear_session` and
`clear_credentials` are small extensions Horus uses to drive the source card.
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import sys
from datetime import date, datetime, time, timedelta
from pathlib import Path
from typing import Any

import mcp.types as types
from mcp.server import Server
from mcp.server.stdio import stdio_server

from . import api, auth, mapping, storage
from .browser import BrowserService
from .paths import CONNECTOR_DIR

log = logging.getLogger("vklass.server")
fixtures_enabled = os.environ.get("VKLASS_FIXTURES") == "1"
SCHOOL_FALLBACK = "3212"

browser = BrowserService()
settings: dict[str, str] = storage.load_settings()
username, password = storage.load_credentials()


def _empty() -> dict[str, Any]:
    return {"type": "object", "properties": {}, "additionalProperties": False}


def _string_map() -> dict[str, Any]:
    return {
        "type": "object",
        "additionalProperties": {"type": "string"},
        "default": {},
    }


TOOLS = [
    types.Tool(
        name="describe",
        description="Who this connector is and what the user must fill in to use it.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="configure",
        description="Receives the field values from describe. Called once, right after start.",
        inputSchema={
            "type": "object",
            "properties": {"settings": _string_map(), "secrets": _string_map()},
            "required": ["settings", "secrets"],
            "additionalProperties": False,
        },
    ),
    types.Tool(
        name="check_auth",
        description="Whether the configured Vklass credentials work right now.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="list_events",
        description="Events between two dates, both included.",
        inputSchema={
            "type": "object",
            "properties": {"from": {"type": "string"}, "to": {"type": "string"}},
            "required": ["from", "to"],
            "additionalProperties": False,
        },
    ),
    types.Tool(
        name="list_notifications",
        description="Notifications posted after a moment in time.",
        inputSchema={
            "type": "object",
            "properties": {"since": {"type": "string"}},
            "required": ["since"],
            "additionalProperties": False,
        },
    ),
    types.Tool(
        name="list_messages",
        description="Message threads with activity after a moment in time.",
        inputSchema={
            "type": "object",
            "properties": {
                "since": {"type": "string"},
                "cursor": {"type": "string"},
            },
            "required": ["since"],
            "additionalProperties": False,
        },
    ),
    types.Tool(
        name="list_courses",
        description="Courses the signed-in user belongs to.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="status",
        description="Optional. Whether credentials and a saved session are present.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="clear_session",
        description="Optional. Forget the saved browser session and close the browser.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="clear_credentials",
        description="Optional. Forget the username, password and saved session.",
        inputSchema=_empty(),
    ),
]


def _fixture_events(from_date: str, to_date: str) -> list[dict[str, Any]]:
    path = CONNECTOR_DIR / "fixtures" / "events.json"
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, list):
        return []
    return [
        event
        for event in data
        if isinstance(event, dict)
        and from_date <= str(event.get("start", ""))[:10] <= to_date
    ]


def _fixture_courses() -> list[dict[str, Any]]:
    path = CONNECTOR_DIR / "fixtures" / "courses.json"
    data = json.loads(path.read_text(encoding="utf-8"))
    return [course for course in data if isinstance(course, dict)] if isinstance(data, list) else []


def _api_range(from_date: date, to_date: date) -> tuple[str, str]:
    start = datetime.combine(from_date, time.min, tzinfo=mapping.TZ)
    end = datetime.combine(to_date, time(23, 59, 59), tzinfo=mapping.TZ)
    return start.isoformat(timespec="seconds"), end.isoformat(timespec="seconds")


def _settings_value(key: str, fallback: str) -> str:
    return settings.get(key) or fallback


async def _signed_in_context():
    if fixtures_enabled:
        return None, True
    context, reused = await auth.ensure_signed_in(browser, username, password)
    return context, reused


async def _check_auth() -> dict[str, Any]:
    if fixtures_enabled:
        return {"ok": True}
    try:
        await _signed_in_context()
        return {"ok": True}
    except auth.AuthError as error:
        return {"ok": False, "message": str(error)}
    except Exception as error:
        log.exception("auth check failed")
        message = str(error).strip() or "Camoufox could not start."
        return {
            "ok": False,
            "message": (
                f"{message} If the browser is missing, run "
                "`connectors/vklass/.venv/Scripts/python -m camoufox fetch`."
            ),
        }


async def _list_events(arguments: dict[str, Any]) -> dict[str, Any]:
    from_date = str(arguments.get("from", ""))
    to_date = str(arguments.get("to", ""))
    date.fromisoformat(from_date)
    date.fromisoformat(to_date)
    if from_date > to_date:
        raise ValueError("from is after to")

    if fixtures_enabled:
        return {
            "events": _fixture_events(from_date, to_date),
            "covered": {"from": from_date, "to": to_date},
        }

    context, _ = await _signed_in_context()
    school_id = _settings_value("school_id", SCHOOL_FALLBACK)
    cursor = date.fromisoformat(from_date)
    last = date.fromisoformat(to_date)
    items: list[dict[str, Any]] = []
    # Vklass is known to be happy with short ranges; keep each request well
    # under a month so a server-side range cap cannot silently truncate the
    # window Horus is about to tombstone against.
    while cursor <= last:
        chunk_end = min(cursor + timedelta(days=27), last)
        start, end = _api_range(cursor, chunk_end)
        items.extend(await api.fullcalendar(context, school_id, start, end))
        cursor = chunk_end + timedelta(days=1)

    return {
        "events": mapping.events_from_fullcalendar(items),
        "covered": {"from": from_date, "to": to_date},
    }


def _since(value: Any) -> datetime:
    text = str(value or "").strip()
    if not text:
        raise ValueError("since is required")
    parsed = datetime.fromisoformat(text.replace("Z", "+00:00"))
    if parsed.tzinfo is None:
        raise ValueError("since must include an offset")
    return parsed


def _fixture_notifications(since: datetime) -> list[dict[str, Any]]:
    path = CONNECTOR_DIR / "fixtures" / "notifications.html"
    notifications = mapping.notifications_from_html(path.read_text(encoding="utf-8"))
    return [
        item
        for item in notifications
        if datetime.fromisoformat(item["posted_at"]) >= since
    ]


def _fixture_messages(since: datetime) -> list[dict[str, Any]]:
    path = CONNECTOR_DIR / "fixtures" / "messages.json"
    data = json.loads(path.read_text(encoding="utf-8"))
    messages = mapping.messages_from_payload(data if isinstance(data, dict) else {})
    return [
        item for item in messages if datetime.fromisoformat(item["sent_at"]) >= since
    ]


async def _list_notifications(arguments: dict[str, Any]) -> dict[str, Any]:
    since = _since(arguments.get("since"))
    if fixtures_enabled:
        return {"notifications": _fixture_notifications(since)}

    context, _ = await _signed_in_context()
    html = await api.notifications_html(context)
    token = api.request_token(html)
    notifications: list[dict[str, Any]] = []
    seen: set[str] = set()
    for _ in range(10):
        for item in mapping.notifications_from_html(html):
            if item["external_id"] in seen:
                continue
            seen.add(item["external_id"])
            notifications.append(item)
        offset = mapping.notifications_next_offset(html)
        if not offset or not token:
            break
        html = await api.notifications_more(context, offset, token)
    notifications = [
        item
        for item in notifications
        if datetime.fromisoformat(item["posted_at"]) >= since
    ]
    notifications.sort(key=lambda item: (item["posted_at"], item["external_id"]), reverse=True)
    return {"notifications": notifications}


async def _list_messages(arguments: dict[str, Any]) -> dict[str, Any]:
    since = _since(arguments.get("since"))
    cursor = arguments.get("cursor")
    cursor = str(cursor) if isinstance(cursor, str) and cursor.strip() else None
    if fixtures_enabled:
        return {"messages": _fixture_messages(since)}

    context, _ = await _signed_in_context()
    html = await api.messages_page(context)
    token = api.request_token(html)
    if cursor:
        if not token:
            raise ValueError("Vklass did not provide a request token for messages.")
        data = await api.messages_more(context, cursor, token)
    else:
        data = mapping.messages_payload_from_html(html)
        if data is None:
            raise ValueError("Vklass returned an unexpected messages page.")
    messages = [
        item
        for item in mapping.messages_from_payload(data)
        if datetime.fromisoformat(item["sent_at"]) >= since
    ]
    next_cursor = data.get("nextPageToken")
    result: dict[str, Any] = {"messages": messages}
    if isinstance(next_cursor, str) and next_cursor:
        result["next_cursor"] = next_cursor
    elif isinstance(next_cursor, int):
        result["next_cursor"] = str(next_cursor)
    return result


async def _list_courses() -> dict[str, Any]:
    if fixtures_enabled:
        return {"courses": _fixture_courses()}

    context, _ = await _signed_in_context()
    html = await api.courses_html(context)
    data = mapping.courses_payload_from_html(html)
    if data is None:
        raise ValueError("Vklass returned an unexpected courses page.")
    return {"courses": mapping.courses_from_payload(data)}


async def _call(name: str, arguments: dict[str, Any]) -> dict[str, Any]:
    global username, password, settings, fixtures_enabled

    if name == "describe":
        return {
            "contract_version": 1,
            "id": "vklass",
            "name": "Vklass",
            "fields": [
                {
                    "key": "username",
                    "label": "Vklass username",
                    "help": "The same login you use on app.vklass.se.",
                    "secret": True,
                    "required": True,
                },
                {
                    "key": "password",
                    "label": "Vklass password",
                    "help": "Kept in the connector's own .session folder, not in the vault yet.",
                    "secret": True,
                    "required": True,
                },
                {
                    "key": "school_id",
                    "label": "School ID",
                    "help": "Defaults to 3212 (International High School).",
                    "secret": False,
                    "required": False,
                },
            ],
            "notifications": True,
            "messages": True,
            "courses": True,
            "persistent": True,
        }

    if name == "configure":
        incoming_settings = arguments.get("settings") or {}
        incoming_secrets = arguments.get("secrets") or {}
        if isinstance(incoming_settings, dict):
            if incoming_settings.get("fixtures") == "1":
                fixtures_enabled = True
            for key, value in incoming_settings.items():
                if key == "fixtures":
                    continue
                if isinstance(value, str) and value.strip():
                    settings[str(key)] = value.strip()
            storage.save_settings(settings)
        if isinstance(incoming_secrets, dict):
            new_user = incoming_secrets.get("username")
            new_password = incoming_secrets.get("password")
            if isinstance(new_user, str) and isinstance(new_password, str) and new_user and new_password:
                username, password = new_user, new_password
                if not fixtures_enabled:
                    storage.save_credentials(username, password)
            elif not username or not password:
                username, password = storage.load_credentials()
        return {"ok": True}

    if name == "check_auth":
        return await _check_auth()

    if name == "list_events":
        return await _list_events(arguments)

    if name == "list_notifications":
        return await _list_notifications(arguments)

    if name == "list_messages":
        return await _list_messages(arguments)

    if name == "list_courses":
        return await _list_courses()

    if name == "status":
        if fixtures_enabled:
            return {"configured": True, "has_session": True}
        return {
            "configured": bool(username and password),
            "has_session": bool(storage.load_session()),
        }

    if name == "clear_session":
        await auth.clear(browser)
        return {"ok": True}

    if name == "clear_credentials":
        storage.clear_credentials()
        storage.clear_session()
        username, password = "", ""
        await browser.close()
        return {"ok": True}

    raise ValueError(f"unknown tool: {name}")


async def list_tools(_context, _params) -> types.ListToolsResult:
    return types.ListToolsResult(tools=TOOLS)


async def call_tool(_context, params) -> types.CallToolResult:
    name = params.name
    arguments = params.arguments or {}
    try:
        result = await _call(name, arguments)
    except auth.AuthError as error:
        return types.CallToolResult(
            content=[types.TextContent(type="text", text=str(error))],
            isError=True,
        )
    except Exception as error:
        log.exception("tool %s failed", name)
        message = str(error).strip() or "the connector failed"
        return types.CallToolResult(
            content=[types.TextContent(type="text", text=message)],
            isError=True,
        )
    return types.CallToolResult(
        content=[types.TextContent(type="text", text=json.dumps(result, ensure_ascii=False))],
        structuredContent=result,
    )


async def _serve() -> None:
    server = Server(
        "horus-vklass",
        version="0.1.0",
        on_list_tools=list_tools,
        on_call_tool=call_tool,
    )
    try:
        async with stdio_server() as (read_stream, write_stream):
            await server.run(read_stream, write_stream, server.create_initialization_options())
    finally:
        await browser.close()


def main() -> None:
    logging.basicConfig(
        level=os.environ.get("VKLASS_LOG_LEVEL", "INFO").upper(),
        stream=sys.stderr,
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    try:
        asyncio.run(_serve())
    except KeyboardInterrupt:
        pass
