"""Vklass SAML sign-in and the session check."""

from __future__ import annotations

import logging
from typing import Any

from playwright.async_api import BrowserContext

from . import storage
from .browser import BrowserService

log = logging.getLogger("vklass.auth")

APP = "https://app.vklass.se/"
LOGIN_URL = "https://auth.vklass.se/organisation/189"
SCOREBOARD = APP + "Account/Scoreboard"
REQUEST_HEADERS = {"X-Requested-With": "XMLHttpRequest"}


class AuthError(Exception):
    """A problem the person using Horus can fix (bad sign-in, missing browser)."""


async def scoreboard_ok(context: BrowserContext) -> bool:
    try:
        response = await context.request.get(SCOREBOARD, headers=REQUEST_HEADERS, timeout=30_000)
        content_type = response.headers.get("content-type", "")
        return response.status == 200 and "json" in content_type
    except Exception:
        log.debug("scoreboard check failed", exc_info=True)
        return False


async def _login(context: BrowserContext, username: str, password: str) -> None:
    page = await context.new_page()
    try:
        await page.goto(LOGIN_URL, wait_until="domcontentloaded", timeout=60_000)
        await page.wait_for_timeout(800)
        try:
            await page.click("a.vk-idp", timeout=15_000)
        except Exception:
            # Some sessions go straight to the form.
            pass
        await page.wait_for_selector("#username", timeout=60_000)
        await page.fill("#username", username)
        await page.fill("#password", password)
        async with page.expect_navigation(wait_until="domcontentloaded", timeout=90_000):
            await page.evaluate(
                """() => {
                    const form = Array.from(document.forms).find(f => f.querySelector('#password'));
                    if (!form) throw new Error('login form not found');
                    const button = form.querySelector('input[type=submit], button[type=submit], button');
                    if (button) button.click(); else form.submit();
                }"""
            )
        for _ in range(10):
            await page.wait_for_timeout(2_000)
            if "auth.goteborg.se" not in page.url:
                break
        await page.wait_for_timeout(2_500)
        if "auth.goteborg.se" in page.url:
            body = (await page.content())[:4000].lower()
            if "incorrect" in body or "fel" in body or "invalid" in body:
                raise AuthError("Vklass rejected the username or password.")
            raise AuthError("Vklass did not finish signing in. Try again, or sign in once in a browser.")
    finally:
        await page.close()


async def sign_in(
    browser: BrowserService,
    username: str,
    password: str,
) -> tuple[BrowserContext, bool]:
    """Return a context that is signed in, and whether it already had a session."""
    saved = storage.load_session()
    if saved:
        context = await browser.context(saved)
        if await scoreboard_ok(context):
            log.info("reused the saved Vklass session")
            return context, True
        log.info("saved session expired; signing in again")

    if not username or not password:
        raise AuthError("Enter your Vklass username and password first.")

    # Start clean: an expired or partial context can keep redirecting.
    context = await browser.restart(None)
    await _login(context, username, password)
    if not await scoreboard_ok(context):
        raise AuthError("Vklass accepted the login but the session is not usable yet. Try again.")
    state = await browser.storage_state()
    if state:
        storage.save_session(state)
    return context, False


async def ensure_signed_in(
    browser: BrowserService,
    username: str,
    password: str,
) -> tuple[BrowserContext, bool]:
    return await sign_in(browser, username, password)


async def clear(browser: BrowserService) -> None:
    storage.clear_session()
    await browser.close()
