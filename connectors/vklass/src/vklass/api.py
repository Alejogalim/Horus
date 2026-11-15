"""Read-only Vklass HTTP calls, made through the authenticated browser context."""

from __future__ import annotations

import re
from typing import Any

from playwright.async_api import BrowserContext

APP = "https://app.vklass.se/"
HEADERS = {"X-Requested-With": "XMLHttpRequest"}


class VklassError(Exception):
    """The source answered with something we cannot use."""


def decode_html(body: bytes) -> str:
    """Vklass renders Swedish text as Windows-1252, not UTF-8."""
    try:
        return body.decode("utf-8")
    except UnicodeDecodeError:
        return body.decode("cp1252", errors="replace")


async def fullcalendar(
    context: BrowserContext,
    school_id: str,
    start: str,
    end: str,
) -> list[dict[str, Any]]:
    response = await context.request.post(
        APP + "Events/FullCalendar",
        form={"schoolId": school_id, "start": start, "end": end},
        headers=HEADERS,
        timeout=90_000,
    )
    if response.status != 200:
        raise VklassError(f"Vklass answered {response.status} for the schedule.")
    data = await response.json()
    if not isinstance(data, list):
        raise VklassError("Vklass returned an unexpected schedule shape.")
    return data


def request_token(html: str) -> str | None:
    match = re.search(
        r'name="__RequestVerificationToken" type="hidden" value="([^"]+)"',
        html,
    )
    return match.group(1) if match else None


async def courses_html(context: BrowserContext) -> str:
    response = await context.request.get(
        APP + "Groups/Discover/Current",
        headers=HEADERS,
        timeout=60_000,
    )
    if response.status != 200:
        raise VklassError(f"Vklass answered {response.status} for courses.")
    return decode_html(await response.body())


async def notifications_html(context: BrowserContext) -> str:
    response = await context.request.get(
        APP + "Notifications/List",
        headers=HEADERS,
        timeout=60_000,
    )
    if response.status != 200:
        raise VklassError(f"Vklass answered {response.status} for notifications.")
    return decode_html(await response.body())


async def notifications_more(
    context: BrowserContext,
    offset_id: str,
    token: str,
) -> str:
    response = await context.request.post(
        APP + "Notifications/LoadMore",
        form={"offsetId": offset_id, "__RequestVerificationToken": token},
        headers={**HEADERS, "Referer": APP + "Notifications/List"},
        timeout=60_000,
    )
    if response.status != 200:
        raise VklassError(f"Vklass answered {response.status} for more notifications.")
    return decode_html(await response.body())


async def messages_page(context: BrowserContext) -> str:
    response = await context.request.get(
        APP + "Communication/Messenger/Messages",
        headers=HEADERS,
        timeout=60_000,
    )
    if response.status != 200:
        raise VklassError(f"Vklass answered {response.status} for messages.")
    return decode_html(await response.body())


async def messages_more(
    context: BrowserContext,
    next_page_token: str,
    token: str,
) -> dict[str, Any]:
    response = await context.request.post(
        APP + "Communication/Messenger/LoadMoreMessages",
        form={
            "FolderId": "0",
            "NextPageToken": next_page_token,
            "__RequestVerificationToken": token,
        },
        headers={**HEADERS, "Referer": APP + "Communication/Messenger/Messages"},
        timeout=60_000,
    )
    if response.status != 200:
        raise VklassError(f"Vklass answered {response.status} for more messages.")
    data = await response.json()
    if not isinstance(data, dict):
        raise VklassError("Vklass returned an unexpected message shape.")
    return data
