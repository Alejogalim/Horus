"""Session checks and the manual Google sign-in state machine."""

from __future__ import annotations

import asyncio
import logging
import re
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Any

from playwright.async_api import BrowserContext, Page

from . import storage
from .browser import BrowserService
from .paths import profile_dir

log = logging.getLogger("google.auth")

MAIL = "https://mail.google.com"
CLASSROOM = "https://classroom.google.com"
INBOX = MAIL + "/mail/u/{index}/#inbox"
HOME = CLASSROOM + "/u/{index}/h"


class AuthError(Exception):
    """A problem the person using Horus can fix (sign in again, close a window)."""


@dataclass
class AuthReport:
    ok: bool
    gmail: bool = False
    classroom: bool = False
    message: str | None = None
    account_index: int | None = None


def _account_index(value: str | int | None) -> int:
    try:
        number = int(str(value or "0"))
    except ValueError:
        return 0
    return number if number >= 0 else 0


def _index_from_url(url: str) -> int | None:
    match = re.search(r"/(?:mail/)?u/(\d+)/", url)
    return int(match.group(1)) if match else None


def _needs_auth(url: str) -> str | None:
    host = url.split("/", 3)[2].lower() if "//" in url else ""
    if "accounts.google.com" in host:
        return "Google needs you to sign in again. Use Sign in with Google."
    if "consent.google.com" in host or "/consent" in url:
        return "Google is asking for consent. Finish it in the sign-in window."
    if "sorry/index" in url or "/sorry/" in url:
        return (
            "Google blocked this browser session. Stop and sign in manually from "
            "the sign-in window; do not retry quickly."
        )
    return None


async def _visible(page: Page, selector: str) -> bool:
    try:
        handle = await page.query_selector(selector)
        return handle is not None
    except Exception:
        return False


async def _gmail_ready(page: Page) -> bool:
    if _needs_auth(page.url):
        return False
    if not page.url.startswith(MAIL + "/"):
        return False
    # An empty inbox still has the main pane; rows are the strongest signal.
    return await _visible(page, "tr.zA") or await _visible(page, "div[role='main']")


async def _classroom_ready(page: Page) -> bool:
    if _needs_auth(page.url):
        return False
    if not page.url.startswith(CLASSROOM + "/"):
        return False
    return (
        await _visible(page, "a[href*='/c/']")
        or await _visible(page, "[data-course-id]")
        or await _visible(page, "main")
        or await _visible(page, "[role='main']")
    )


async def _wait_ready(page: Page, ready, timeout_ms: int = 20_000) -> bool:
    deadline = asyncio.get_running_loop().time() + timeout_ms / 1000
    while asyncio.get_running_loop().time() < deadline:
        if _needs_auth(page.url):
            return False
        if await ready(page):
            return True
        await asyncio.sleep(1)
    return await ready(page)


async def check_context(
    context: BrowserContext,
    account_index: str | int | None = None,
) -> AuthReport:
    index = _account_index(account_index)
    page = await context.new_page()
    try:
        await page.goto(INBOX.format(index=index), wait_until="domcontentloaded", timeout=90_000)
        blocked = _needs_auth(page.url)
        if blocked:
            return AuthReport(False, message=blocked)
        gmail = await _wait_ready(page, _gmail_ready)
        detected = _index_from_url(page.url)
        if detected is not None:
            index = detected
        if not gmail:
            return AuthReport(
                False,
                message=(
                    "Gmail did not become usable. Finish signing in in the Google "
                    "sign-in window, then try again."
                ),
            )

        await page.goto(HOME.format(index=index), wait_until="domcontentloaded", timeout=90_000)
        blocked = _needs_auth(page.url)
        if blocked:
            return AuthReport(False, gmail=True, message=blocked)
        classroom = await _wait_ready(page, _classroom_ready)
        if not classroom:
            return AuthReport(
                False,
                gmail=True,
                message=(
                    "Google Classroom did not become usable. Finish signing in in "
                    "the Google sign-in window, then try again."
                ),
            )
        return AuthReport(True, gmail=True, classroom=True, account_index=index)
    finally:
        try:
            await page.close()
        except Exception:
            log.debug("could not close the check page", exc_info=True)


async def check_auth(
    browser: BrowserService,
    account_index: str | int | None = None,
) -> AuthReport:
    if not profile_dir().exists():
        return AuthReport(
            False,
            message="Sign in with Google from the Connector tab first.",
        )
    context = await browser.context()
    report = await check_context(context, account_index)
    if report.ok:
        if report.account_index is not None:
            settings = storage.load_settings()
            settings["account_index"] = str(report.account_index)
            storage.save_settings(settings)
        storage.save_marker(
            {
                "signed_in_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
                "account_index": report.account_index,
            }
        )
    return report


def has_marker() -> bool:
    return profile_dir().exists() and storage.load_marker() is not None


def _short(error: Exception) -> str:
    text = str(error).strip().splitlines()[0] if str(error).strip() else ""
    return text[:400] or "The Google browser failed to start."


class SignInManager:
    """One headed window, monitored while the person signs in.

    The window stays open until `finish` (the Done button) or `cancel`. `finish`
    closes it, then validates the same profile headlessly before writing the
    session marker.
    """

    def __init__(self, browser: BrowserService) -> None:
        self.browser = browser
        self._lock = asyncio.Lock()
        self._task: asyncio.Task[None] | None = None
        self._context: BrowserContext | None = None
        self._gmail = False
        self._classroom = False
        self._account_index: int | None = None
        self._state = "idle"
        self._message: str | None = None

    def status(self) -> dict[str, Any]:
        return {
            "state": self._state,
            "gmail": self._gmail,
            "classroom": self._classroom,
            "message": self._message,
        }

    def active(self) -> bool:
        return self._state in ("launching", "waiting", "ready", "finishing")

    def headed_context(self) -> BrowserContext | None:
        return self._context

    def _set(self, state: str, message: str | None) -> None:
        self._state = state
        self._message = message
        try:
            storage.save_signin(
                {
                    **self.status(),
                    "updated_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
                }
            )
        except OSError:
            log.debug("could not persist the sign-in state", exc_info=True)

    async def start(self) -> dict[str, Any]:
        async with self._lock:
            if self.active():
                return self.status()
            self._gmail = False
            self._classroom = False
            self._account_index = None
            self._set("launching", "Starting the Google sign-in window.")
            try:
                context = await self.browser.start_headed()
                self._context = context
                page = await context.new_page()
                await page.goto(
                    INBOX.format(index=_account_index(storage.load_settings().get("account_index"))),
                    wait_until="domcontentloaded",
                    timeout=90_000,
                )
                self._task = asyncio.create_task(self._monitor(context, page))
                self._set(
                    "waiting",
                    "Sign in to Google in the window that just opened, then click Done in Horus.",
                )
            except Exception as error:
                log.exception("could not start Google sign-in")
                self._context = None
                self._set("failed", _short(error))
            return self.status()

    async def _monitor(self, context: BrowserContext, page: Page) -> None:
        classroom_page: Page | None = None
        try:
            while self._state in ("launching", "waiting", "ready"):
                await asyncio.sleep(2)
                if page.is_closed():
                    self._set("closed", "The sign-in window was closed. Click Done to check the session.")
                    return
                if not self._gmail:
                    self._gmail = await _gmail_ready(page)
                    detected = _index_from_url(page.url)
                    if detected is not None:
                        self._account_index = detected
                if self._gmail and not self._classroom:
                    if classroom_page is None or classroom_page.is_closed():
                        try:
                            classroom_page = await context.new_page()
                            await classroom_page.goto(
                                HOME.format(
                                    index=self._account_index
                                    if self._account_index is not None
                                    else _account_index(storage.load_settings().get("account_index"))
                                ),
                                wait_until="domcontentloaded",
                                timeout=90_000,
                            )
                        except Exception:
                            classroom_page = None
                    elif await _classroom_ready(classroom_page):
                        self._classroom = True
                if self._gmail and self._classroom:
                    self._set("ready", "Signed in. Click Done in Horus.")
                else:
                    self._publish_waiting()
        except asyncio.CancelledError:
            raise
        except Exception as error:
            log.exception("Google sign-in monitor failed")
            self._set("failed", _short(error))

    def _publish_waiting(self) -> None:
        if self._state != "waiting":
            return
        self._message = (
            "Waiting for Google sign-in. "
            f"Gmail: {'ok' if self._gmail else 'waiting'}, "
            f"Classroom: {'ok' if self._classroom else 'waiting'}."
        )
        try:
            storage.save_signin(
                {
                    **self.status(),
                    "updated_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
                }
            )
        except OSError:
            pass

    async def finish(self) -> dict[str, Any]:
        async with self._lock:
            if self._state not in ("launching", "waiting", "ready", "closed", "failed"):
                return self.status()
            self._set("finishing", "Closing the sign-in window and checking the session.")
            await self._stop_monitor()
            await self.browser.close()
            self._context = None
            try:
                context = await self.browser.context()
                report = await check_context(
                    context, self._account_index if self._account_index is not None else None
                )
                if not report.ok:
                    self._set("failed", report.message)
                    return self.status()
                if report.account_index is not None:
                    settings = storage.load_settings()
                    settings["account_index"] = str(report.account_index)
                    storage.save_settings(settings)
                storage.save_marker(
                    {
                        "signed_in_at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
                        "account_index": report.account_index,
                    }
                )
                self._gmail = True
                self._classroom = True
                self._set("idle", None)
            except Exception as error:
                log.exception("could not validate the Google session")
                self._set("failed", _short(error))
            return self.status()

    async def cancel(self) -> dict[str, Any]:
        async with self._lock:
            await self._stop_monitor()
            await self.browser.close()
            self._context = None
            self._gmail = False
            self._classroom = False
            self._set("idle", None)
            return self.status()

    async def shutdown(self) -> None:
        await self._stop_monitor()
        await self.browser.close()
        self._context = None

    async def _stop_monitor(self) -> None:
        task = self._task
        self._task = None
        if task is not None and not task.done():
            task.cancel()
            await asyncio.gather(task, return_exceptions=True)
