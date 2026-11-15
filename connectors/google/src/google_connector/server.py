"""MCP tools exposed to Horus for Gmail and Google Classroom.

The connector is read-only. `describe`, `configure`, `check_auth` and
`list_events` are required by the contract; the rest are additive tools used by
the Connector screen. `sign_in_*` drives the manual Camoufox window.
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import sys
from datetime import date, datetime
from typing import Any

import mcp.types as types
from mcp.server import Server
from mcp.server.stdio import stdio_server

from . import api, auth, mapping, storage
from .browser import BrowserService
from .paths import CONNECTOR_DIR, profile_dir

log = logging.getLogger("google.server")
fixtures_enabled = os.environ.get("GOOGLE_FIXTURES") == "1"

browser = BrowserService()
sign_in = auth.SignInManager(browser)
gmail_page = api.GmailInboxPage()
settings: dict[str, str] = storage.load_settings()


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
        description="Whether the saved Google browser session is usable right now.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="list_events",
        description="Classroom deadlines between two dates, both included.",
        inputSchema={
            "type": "object",
            "properties": {"from": {"type": "string"}, "to": {"type": "string"}},
            "required": ["from", "to"],
            "additionalProperties": False,
        },
    ),
    types.Tool(
        name="list_messages",
        description="Gmail inbox threads with activity after a moment in time.",
        inputSchema={
            "type": "object",
            "properties": {
                "since": {"type": "string"},
                "cursor": {"type": "string"},
                "refresh": {"type": "boolean"},
            },
            "required": ["since"],
            "additionalProperties": False,
        },
    ),
    types.Tool(
        name="list_courses",
        description="Google Classroom courses the signed-in user belongs to.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="status",
        description="Whether a Google browser profile and a signed-in session exist.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="sign_in_start",
        description="Open a headed Camoufox window so the user can sign in to Google manually.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="sign_in_status",
        description="Current state of the manual Google sign-in window.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="sign_in_finish",
        description="Close the sign-in window, validate the session headlessly, and save it.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="sign_in_cancel",
        description="Close the sign-in window without saving a session marker.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="clear_session",
        description="Forget the Google browser profile and session.",
        inputSchema=_empty(),
    ),
    types.Tool(
        name="clear_credentials",
        description="Alias for clear_session; Google has no stored credentials.",
        inputSchema=_empty(),
    ),
]


def _fixture(name: str) -> str:
    return (CONNECTOR_DIR / "fixtures" / name).read_text(encoding="utf-8")


def _fixture_courses(account_index: int = 0) -> list[dict[str, Any]]:
    return mapping.courses_from_classroom(_fixture("classroom_courses.html"), account_index)


def _fixture_events(from_date: str, to_date: str, account_index: int = 0) -> list[dict[str, Any]]:
    return mapping.events_from_classroom(
        _fixture("classroom_deadlines.html"),
        _fixture_courses(account_index),
        from_date,
        to_date,
        account_index,
    )


def _fixture_messages(since: datetime, account_index: int = 0) -> list[dict[str, Any]]:
    messages = mapping.messages_from_gmail(_fixture("gmail_inbox.html"), account_index)
    return [
        item for item in messages if datetime.fromisoformat(item["sent_at"]) >= since
    ]


def _account_index() -> int:
    try:
        return max(0, int(settings.get("account_index", "0")))
    except ValueError:
        return 0


def _since(value: Any) -> datetime:
    text = str(value or "").strip()
    if not text:
        raise ValueError("since is required")
    parsed = datetime.fromisoformat(text.replace("Z", "+00:00"))
    if parsed.tzinfo is None:
        raise ValueError("since must include an offset")
    return parsed


async def _check_auth() -> dict[str, Any]:
    if fixtures_enabled:
        return {"ok": True}
    if sign_in.active():
        return {
            "ok": False,
            "message": "Finish or cancel the Google sign-in window first.",
        }
    # The check opens its own Gmail page; never race the warm inbox tab.
    await gmail_page.close()
    try:
        report = await auth.check_auth(browser, _account_index())
        result: dict[str, Any] = {"ok": report.ok}
        if report.message:
            result["message"] = report.message
        return result
    except auth.AuthError as error:
        return {"ok": False, "message": str(error)}
    except Exception as error:
        log.exception("Google auth check failed")
        return {
            "ok": False,
            "message": str(error).strip() or "Camoufox could not start.",
        }


async def _list_events(arguments: dict[str, Any]) -> dict[str, Any]:
    from_date = str(arguments.get("from", ""))
    to_date = str(arguments.get("to", ""))
    date.fromisoformat(from_date)
    date.fromisoformat(to_date)
    if from_date > to_date:
        raise ValueError("from is after to")
    index = _account_index()
    if fixtures_enabled:
        return {
            "events": _fixture_events(from_date, to_date, index),
            "covered": {"from": from_date, "to": to_date},
        }
    context = await browser.context()
    today = datetime.now(mapping.TZ).date().isoformat()
    effective_from = max(from_date, today)
    if effective_from > to_date:
        return {"events": [], "covered": {"from": to_date, "to": to_date}}
    events = mapping.events_from_classroom(
        await api.classroom_deadlines_html(context, index),
        (),
        effective_from,
        to_date,
        index,
    )
    return {
        "events": events,
        "covered": {"from": effective_from, "to": to_date},
    }


async def _list_courses() -> dict[str, Any]:
    index = _account_index()
    if fixtures_enabled:
        return {"courses": _fixture_courses(index)}
    context = await browser.context()
    return {
        "courses": mapping.courses_from_classroom(
            await api.classroom_home_html(context, index), index
        )
    }


async def _list_messages(arguments: dict[str, Any]) -> dict[str, Any]:
    since = _since(arguments.get("since"))
    index = _account_index()
    if fixtures_enabled:
        return {"messages": _fixture_messages(since, index)}
    html = await gmail_page.read(
        browser, index, refresh=bool(arguments.get("refresh"))
    )
    messages = mapping.messages_from_gmail(html, index)
    return {
        "messages": [
            item
            for item in messages
            if datetime.fromisoformat(item["sent_at"]) >= since
        ]
    }


async def _clear_session() -> dict[str, Any]:
    if fixtures_enabled:
        return {"ok": True}
    await gmail_page.close()
    await sign_in.cancel()
    storage.clear_marker()
    try:
        storage.remove_profile()
    except OSError as error:
        return {
            "ok": False,
            "message": (
                "The Google profile is still in use. Close the sign-in window and "
                f"try again. ({error})"
            ),
        }
    return {"ok": True}


async def _call(name: str, arguments: dict[str, Any]) -> dict[str, Any]:
    global settings, fixtures_enabled

    if name == "describe":
        return {
            "contract_version": 1,
            "id": "google",
            "name": "Google",
            "fields": [
                {
                    "key": "account_index",
                    "label": "Gmail account index",
                    "help": "Defaults to 0. Change it only if you use several Google accounts.",
                    "secret": False,
                    "required": False,
                }
            ],
            "notifications": False,
            "messages": True,
            "courses": True,
            "persistent": True,
        }

    if name == "configure":
        incoming_settings = arguments.get("settings") or {}
        if isinstance(incoming_settings, dict):
            if incoming_settings.get("fixtures") == "1":
                fixtures_enabled = True
            for key, value in incoming_settings.items():
                if key == "fixtures":
                    continue
                if isinstance(value, str) and value.strip():
                    settings[str(key)] = value.strip()
            storage.save_settings(settings)
        return {"ok": True}

    if name == "check_auth":
        return await _check_auth()

    if name == "list_events":
        return await _list_events(arguments)

    if name == "list_messages":
        return await _list_messages(arguments)

    if name == "list_courses":
        return await _list_courses()

    if name == "status":
        if fixtures_enabled:
            return {"configured": True, "has_session": True}
        return {
            "configured": profile_dir().exists(),
            "has_session": auth.has_marker(),
            "sign_in": sign_in.status(),
        }

    if name == "sign_in_start":
        if fixtures_enabled:
            return {"state": "idle", "gmail": True, "classroom": True, "message": None}
        await gmail_page.close()
        return await sign_in.start()

    if name == "sign_in_status":
        if fixtures_enabled:
            return {"state": "idle", "gmail": True, "classroom": True, "message": None}
        return sign_in.status()

    if name == "sign_in_finish":
        if fixtures_enabled:
            return {"state": "idle", "gmail": True, "classroom": True, "message": None}
        return await sign_in.finish()

    if name == "sign_in_cancel":
        if fixtures_enabled:
            return {"state": "idle", "gmail": True, "classroom": True, "message": None}
        return await sign_in.cancel()

    if name in ("clear_session", "clear_credentials"):
        return await _clear_session()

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
        "horus-google",
        version="0.1.0",
        on_list_tools=list_tools,
        on_call_tool=call_tool,
    )
    try:
        async with stdio_server() as (read_stream, write_stream):
            await server.run(read_stream, write_stream, server.create_initialization_options())
    finally:
        await gmail_page.close()
        await sign_in.shutdown()


def main() -> None:
    logging.basicConfig(
        level=os.environ.get("GOOGLE_LOG_LEVEL", "INFO").upper(),
        stream=sys.stderr,
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    try:
        asyncio.run(_serve())
    except KeyboardInterrupt:
        pass
