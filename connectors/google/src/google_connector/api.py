"""Read-only page loads, made through the authenticated browser context."""

from __future__ import annotations

import asyncio
import json
import logging
import os
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from playwright.async_api import BrowserContext, Page

from .auth import CLASSROOM, HOME, INBOX, MAIL, AuthError, _needs_auth
from .browser import BrowserService

log = logging.getLogger("google.api")

GMAIL_INBOX = INBOX
CLASSROOM_HOME = HOME
CLASSROOM_VIEWS = {
    "todo": CLASSROOM + "/u/{index}/a/not-turned-in/all",
    "calendar": CLASSROOM + "/u/{index}/calendar/this-week/course/all",
}
DEFAULT_DEADLINES_VIEW = "todo"


async def _open(
    context: BrowserContext,
    url: str,
    wait_for: str,
    timeout_ms: int = 90_000,
) -> Page:
    page = await context.new_page()
    try:
        await page.goto(url, wait_until="domcontentloaded", timeout=timeout_ms)
        blocked = _needs_auth(page.url)
        if blocked:
            raise AuthError(blocked)
        try:
            await page.wait_for_selector(wait_for, timeout=30_000)
        except Exception:
            # Some views render empty; the caller's parser handles that.
            log.debug("selector %s did not appear on %s", wait_for, page.url)
        await page.wait_for_timeout(1_500)
        return page
    except Exception:
        try:
            await page.close()
        except Exception:
            pass
        raise


def _gmail_refresh_ttl() -> float:
    raw = os.environ.get("HORUS_GOOGLE_GMAIL_REFRESH_SECS", "600")
    try:
        seconds = int(raw)
    except ValueError:
        seconds = 600
    return float(min(3600, max(120, seconds)))


class GmailInboxPage:
    """One warm Gmail inbox tab, read without navigating on every poll.

    Horus asks for the inbox often. The connector keeps the tab open on the
    current headless context and only navigates back to the inbox when the tab
    is missing, closed, belongs to an old context, or the refresh TTL expired.
    """

    def __init__(self) -> None:
        self._lock = asyncio.Lock()
        self._page: Page | None = None
        self._context: BrowserContext | None = None
        self._last_refresh = 0.0

    async def read(
        self,
        browser: BrowserService,
        account_index: int,
        refresh: bool = False,
    ) -> str:
        async with self._lock:
            context = await browser.context()
            page = self._page
            if page is not None and (
                page.is_closed() or self._context is not context
            ):
                page = None
            if page is None:
                page = await context.new_page()
                self._page = page
                self._context = context
                refresh = True

            blocked = _needs_auth(page.url)
            if blocked:
                await self._close_locked()
                raise AuthError(blocked)

            if refresh or not page.url.startswith(MAIL + "/") or self._due():
                await self._navigate(page, account_index)

            return await page.content()

    async def refresh(self, browser: BrowserService, account_index: int) -> str:
        return await self.read(browser, account_index, refresh=True)

    async def close(self) -> None:
        async with self._lock:
            await self._close_locked()

    def _due(self) -> bool:
        return (time.monotonic() - self._last_refresh) >= _gmail_refresh_ttl()

    async def _navigate(self, page: Page, account_index: int) -> None:
        await page.goto(
            GMAIL_INBOX.format(index=account_index),
            wait_until="domcontentloaded",
            timeout=90_000,
        )
        blocked = _needs_auth(page.url)
        if blocked:
            await self._close_locked()
            raise AuthError(blocked)
        try:
            await page.wait_for_selector("tr.zA, div[role='main']", timeout=30_000)
        except Exception:
            # An empty inbox still has the main pane; the parser handles it.
            log.debug("gmail rows did not appear on %s", page.url)
        await page.wait_for_timeout(1_000)
        self._last_refresh = time.monotonic()

    async def _close_locked(self) -> None:
        page = self._page
        self._page = None
        self._context = None
        self._last_refresh = 0.0
        if page is not None:
            try:
                await page.close()
            except Exception:
                log.debug("could not close the Gmail tab", exc_info=True)


async def gmail_inbox_html(context: BrowserContext, account_index: int) -> str:
    page = await _open(
        context,
        GMAIL_INBOX.format(index=account_index),
        "tr.zA, div[role='main']",
    )
    try:
        return await page.content()
    finally:
        await page.close()


async def classroom_home_html(context: BrowserContext, account_index: int) -> str:
    page = await _open(
        context,
        CLASSROOM_HOME.format(index=account_index),
        "a[href*='/c/'], [data-course-id], main, [role='main']",
    )
    try:
        return await page.content()
    finally:
        await page.close()


async def classroom_deadlines_html(
    context: BrowserContext,
    account_index: int,
    view: str = DEFAULT_DEADLINES_VIEW,
) -> str:
    template = CLASSROOM_VIEWS.get(view, CLASSROOM_VIEWS[DEFAULT_DEADLINES_VIEW])
    page = await _open(
        context,
        template.format(index=account_index),
        "main, [role='main']",
    )
    try:
        try:
            await page.wait_for_selector("a[href*='/a/']", timeout=15_000)
        except Exception:
            log.debug("no assignment links appeared on %s", page.url)
        await page.wait_for_timeout(1_000)
        return await page.content()
    finally:
        await page.close()


async def _page_meta(page: Page) -> dict[str, Any]:
    try:
        return await page.evaluate(
            """() => ({
                userAgent: navigator.userAgent,
                language: navigator.language,
                languages: navigator.languages,
                timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
                screen: [screen.width, screen.height],
                window: [window.outerWidth, window.outerHeight],
                devicePixelRatio: window.devicePixelRatio,
            })"""
        )
    except Exception:
        return {}


async def capture_recon(
    context: BrowserContext,
    account_index: int,
    out_dir: Path,
) -> dict[str, Any]:
    """Save sanitized page HTML/screenshots for selector reconnaissance."""
    out_dir.mkdir(parents=True, exist_ok=True)
    targets = [
        ("gmail_inbox", GMAIL_INBOX.format(index=account_index), "tr.zA, div[role='main']"),
        ("classroom_home", CLASSROOM_HOME.format(index=account_index), "a[href*='/c/'], [data-course-id], main"),
        ("classroom_todo", CLASSROOM_VIEWS["todo"].format(index=account_index), "main, [role='main']"),
        ("classroom_calendar", CLASSROOM_VIEWS["calendar"].format(index=account_index), "main, [role='main']"),
    ]
    meta: dict[str, Any] = {
        "captured_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "pages": [],
    }
    for name, url, wait_for in targets:
        entry: dict[str, Any] = {"name": name, "requested_url": url}
        page: Page | None = None
        try:
            page = await _open(context, url, wait_for)
            entry["final_url"] = page.url
            entry["meta"] = await _page_meta(page)
            (out_dir / f"{name}.html").write_text(await page.content(), encoding="utf-8")
            try:
                await page.screenshot(path=str(out_dir / f"{name}.png"), full_page=False)
            except Exception:
                log.debug("screenshot failed for %s", name, exc_info=True)
            entry["ok"] = True
        except Exception as error:
            log.warning("recon capture failed for %s: %s", name, error)
            entry["ok"] = False
            entry["error"] = str(error).splitlines()[0][:300]
        finally:
            if page is not None:
                try:
                    await page.close()
                except Exception:
                    pass
        meta["pages"].append(entry)
    (out_dir / "meta.json").write_text(
        json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return meta
