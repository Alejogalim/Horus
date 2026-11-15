#!/usr/bin/env python3
"""Open a headed Camoufox window for manual Google sign-in.

Use this once per profile. The connector then reuses the same profile head-
lessly. With `--capture`, sanitized page HTML and screenshots are saved for
selector reconnaissance after both Gmail and Classroom become usable.
"""

from __future__ import annotations

import argparse
import asyncio
import os
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "src"))

from google_connector import api, auth, storage  # noqa: E402
from google_connector.browser import BrowserService  # noqa: E402


def print_status(status: dict) -> None:
    message = f" - {status['message']}" if status.get("message") else ""
    print(
        f"[{status.get('state')}] gmail={status.get('gmail')} "
        f"classroom={status.get('classroom')}{message}",
        flush=True,
    )


async def run(args: argparse.Namespace) -> int:
    browser = BrowserService()
    manager = auth.SignInManager(browser)
    print("Opening the Google sign-in window...", flush=True)
    print_status(await manager.start())

    deadline = asyncio.get_running_loop().time() + args.timeout
    last: dict | None = None
    try:
        while asyncio.get_running_loop().time() < deadline:
            await asyncio.sleep(2)
            status = manager.status()
            if status != last:
                print_status(status)
                last = dict(status)
            if status["state"] in ("ready", "closed", "failed"):
                break

        if args.capture:
            context = manager.headed_context()
            if context is None:
                print("No headed context is available; skipping capture.", flush=True)
            else:
                out = Path(args.out).expanduser().resolve()
                print(f"Capturing pages to {out}", flush=True)
                index = int(storage.load_settings().get("account_index", "0"))
                meta = await api.capture_recon(context, index, out)
                saved = sum(1 for page in meta["pages"] if page.get("ok"))
                print(f"Captured {saved}/{len(meta['pages'])} pages.", flush=True)

        print("Closing the window and checking the session headlessly...", flush=True)
        status = await manager.finish()
        print_status(status)
        if status["state"] == "idle":
            print("Session saved. The connector can now run headless.", flush=True)
            return 0
        return 1
    except KeyboardInterrupt:
        print("\nCancelling...", flush=True)
        await manager.cancel()
        return 1
    finally:
        await manager.shutdown()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--capture",
        action="store_true",
        help="save sanitized page HTML/screenshots after sign-in",
    )
    parser.add_argument(
        "--out",
        default=os.path.join(tempfile.gettempdir(), "opencode", "google-recon"),
        help="capture directory (default: %TEMP%\\opencode\\google-recon)",
    )
    parser.add_argument("--timeout", type=float, default=900, help="seconds to wait for sign-in")
    args = parser.parse_args()
    try:
        raise SystemExit(asyncio.run(run(args)))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
