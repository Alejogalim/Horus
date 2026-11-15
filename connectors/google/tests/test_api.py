from __future__ import annotations

import os
import sys
import tempfile
import time
import unittest
from pathlib import Path

SESSION = Path(tempfile.mkdtemp(prefix="horus-google-api-"))
os.environ["HORUS_GOOGLE_SESSION_DIR"] = str(SESSION)

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from google_connector import api  # noqa: E402


class FakePage:
    def __init__(self) -> None:
        self.url = "https://mail.google.com/mail/u/0/#inbox"
        self.closed = False
        self.goto_count = 0
        self.next_url: str | None = None

    def is_closed(self) -> bool:
        return self.closed

    async def goto(self, url: str, **_kwargs) -> None:
        self.goto_count += 1
        self.url = self.next_url or url

    async def wait_for_selector(self, *_args, **_kwargs) -> None:
        return None

    async def wait_for_timeout(self, *_args, **_kwargs) -> None:
        return None

    async def content(self) -> str:
        return "<html>inbox</html>"

    async def close(self) -> None:
        self.closed = True


class FakeContext:
    def __init__(self, page: FakePage) -> None:
        self.page = page
        self.opened = 0

    async def new_page(self) -> FakePage:
        self.opened += 1
        return self.page


class FakeBrowser:
    def __init__(self, context: FakeContext) -> None:
        self.context_value = context

    async def context(self) -> FakeContext:
        return self.context_value


class GmailInboxPageTests(unittest.IsolatedAsyncioTestCase):
    def build(self) -> tuple[api.GmailInboxPage, FakePage, FakeBrowser]:
        page = FakePage()
        return api.GmailInboxPage(), page, FakeBrowser(FakeContext(page))

    async def test_passive_read_does_not_navigate_until_the_ttl(self) -> None:
        inbox, page, browser = self.build()
        await inbox.read(browser, 0)
        self.assertEqual(page.goto_count, 1, "the first read opens the inbox")

        await inbox.read(browser, 0)
        self.assertEqual(page.goto_count, 1, "a warm read returns the current DOM")

        inbox._last_refresh = 0.0
        await inbox.read(browser, 0)
        self.assertEqual(page.goto_count, 2, "an expired TTL navigates again")

    async def test_refresh_flag_forces_navigation(self) -> None:
        inbox, page, browser = self.build()
        await inbox.read(browser, 0)
        self.assertEqual(page.goto_count, 1)
        await inbox.read(browser, 0, refresh=True)
        self.assertEqual(page.goto_count, 2)

    async def test_auth_redirect_closes_the_tab(self) -> None:
        inbox, page, browser = self.build()
        page.next_url = "https://accounts.google.com/signin"
        with self.assertRaises(api.AuthError):
            await inbox.read(browser, 0)
        self.assertTrue(page.closed)
        self.assertIsNone(inbox._page)

    async def test_refresh_ttl_is_clamped(self) -> None:
        old = os.environ.get("HORUS_GOOGLE_GMAIL_REFRESH_SECS")
        try:
            os.environ["HORUS_GOOGLE_GMAIL_REFRESH_SECS"] = "1"
            self.assertEqual(api._gmail_refresh_ttl(), 120.0)
            os.environ["HORUS_GOOGLE_GMAIL_REFRESH_SECS"] = "999999"
            self.assertEqual(api._gmail_refresh_ttl(), 3600.0)
            os.environ["HORUS_GOOGLE_GMAIL_REFRESH_SECS"] = "not-a-number"
            self.assertEqual(api._gmail_refresh_ttl(), 600.0)
        finally:
            if old is None:
                os.environ.pop("HORUS_GOOGLE_GMAIL_REFRESH_SECS", None)
            else:
                os.environ["HORUS_GOOGLE_GMAIL_REFRESH_SECS"] = old

    async def test_warm_page_is_reused_across_reads(self) -> None:
        inbox, page, browser = self.build()
        await inbox.read(browser, 0)
        inbox._last_refresh = time.monotonic()
        await inbox.read(browser, 0)
        self.assertEqual(browser.context_value.opened, 1)


if __name__ == "__main__":
    unittest.main()
