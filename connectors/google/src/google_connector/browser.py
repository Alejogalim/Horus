"""One long-lived Camoufox persistent profile, headed for sign-in and headless later."""

from __future__ import annotations

import asyncio
import logging
import platform
from typing import Any

from camoufox.async_api import AsyncCamoufox
from camoufox.fingerprints import get_random_preset
from playwright.async_api import Browser, BrowserContext

from . import storage
from .paths import profile_dir

log = logging.getLogger("google.browser")

TIMEZONE = "Europe/Stockholm"
LOCALE = "en-US"


def host_os() -> str:
    return {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}.get(
        platform.system(), "windows"
    )


def _new_fingerprint() -> dict[str, Any]:
    preset = get_random_preset(os=host_os())
    if not preset:
        raise RuntimeError("Camoufox has no fingerprint presets for this platform.")
    return preset


class BrowserService:
    """Keeps one profile open at a time.

    Headed sign-in and headless reads share the same user data directory, so
    only one context may exist. Callers close the headed window before asking
    for the headless context.
    """

    def __init__(self) -> None:
        self._lock = asyncio.Lock()
        self._camoufox: AsyncCamoufox | None = None
        self._browser: Browser | None = None
        self._context: BrowserContext | None = None
        self._headless = True

    async def context(self) -> BrowserContext:
        async with self._lock:
            if self._context is not None and not self._headless:
                raise RuntimeError("Close or finish the Google sign-in window first.")
            if self._context is None:
                await self._start_locked(headless=True)
            assert self._context is not None
            return self._context

    async def start_headed(self) -> BrowserContext:
        async with self._lock:
            await self._stop_locked()
            await self._start_locked(headless=False)
            assert self._context is not None
            return self._context

    def current_context(self) -> BrowserContext | None:
        return self._context

    def is_headed(self) -> bool:
        return self._context is not None and not self._headless

    async def close(self) -> None:
        async with self._lock:
            await self._stop_locked()

    async def _start_locked(self, headless: bool) -> None:
        fingerprint = storage.load_fingerprint()
        if fingerprint is None:
            fingerprint = _new_fingerprint()
            storage.save_fingerprint(fingerprint)

        log.info(
            "starting camoufox (headless=%s, os=%s, profile=%s)",
            headless,
            host_os(),
            profile_dir(),
        )
        self._camoufox = AsyncCamoufox(
            headless=headless,
            persistent_context=True,
            user_data_dir=str(profile_dir()),
            geoip=False,
            locale=LOCALE,
            os=host_os(),
            fingerprint_preset=fingerprint,
            humanize=True,
            enable_cache=True,
            timezone_id=TIMEZONE,
        )
        launched = await self._camoufox.__aenter__()
        if isinstance(launched, BrowserContext):
            # Persistent context mode: Camoufox owns the context.
            self._browser = None
            self._context = launched
        else:
            self._browser = launched
            self._context = await launched.new_context(
                locale=LOCALE,
                timezone_id=TIMEZONE,
            )
        self._headless = headless

    async def _stop_locked(self) -> None:
        context, browser, camoufox = self._context, self._browser, self._camoufox
        self._context = None
        self._browser = None
        self._camoufox = None
        if browser is not None:
            try:
                await browser.close()
            except Exception:  # already gone is fine
                log.debug("browser close failed", exc_info=True)
        if camoufox is not None:
            try:
                await camoufox.__aexit__(None, None, None)
            except Exception:
                log.debug("camoufox teardown failed", exc_info=True)
        del context
