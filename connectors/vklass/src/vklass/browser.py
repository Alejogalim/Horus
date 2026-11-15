"""One long-lived Camoufox context, started lazily and reset on demand."""

from __future__ import annotations

import asyncio
import logging
from typing import Any

from camoufox.async_api import AsyncCamoufox
from playwright.async_api import Browser, BrowserContext

log = logging.getLogger("vklass.browser")


class BrowserService:
    """Keeps the browser warm for the life of the MCP process.

    Horus keeps the connector process alive while the vault is unlocked, so a
    second sync reuses the already authenticated context. Everything is closed
    when the process exits (lock/quit).
    """

    def __init__(self) -> None:
        self._lock = asyncio.Lock()
        self._camoufox: AsyncCamoufox | None = None
        self._browser: Browser | None = None
        self._context: BrowserContext | None = None

    async def context(self, storage_state: dict[str, Any] | None = None) -> BrowserContext:
        async with self._lock:
            if self._context is None:
                await self._start_locked(storage_state)
            assert self._context is not None
            return self._context

    async def restart(self, storage_state: dict[str, Any] | None = None) -> BrowserContext:
        async with self._lock:
            await self._stop_locked()
            await self._start_locked(storage_state)
            assert self._context is not None
            return self._context

    async def storage_state(self) -> dict[str, Any] | None:
        async with self._lock:
            if self._context is None:
                return None
            return await self._context.storage_state()

    async def close(self) -> None:
        async with self._lock:
            await self._stop_locked()

    async def _start_locked(self, storage_state: dict[str, Any] | None) -> None:
        log.info("starting camoufox")
        self._camoufox = AsyncCamoufox(headless=True, geoip=False, locale="en-US")
        launched = await self._camoufox.__aenter__()
        if isinstance(launched, BrowserContext):
            # Persistent context mode: Camoufox owns the context.
            self._browser = None
            self._context = launched
        else:
            self._browser = launched
            self._context = await launched.new_context(
                storage_state=storage_state,
                locale="en-US",
                timezone_id="Europe/Stockholm",
            )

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
        # `context` is closed by the browser/camoufox teardown.
        del context
