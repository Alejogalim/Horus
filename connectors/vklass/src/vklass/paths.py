"""Where the connector keeps its own state.

Credentials and the browser session live here, not in the Horus vault yet. This
is deliberate for the first slice: the connector owns its files, Horus never
reads them, and the folder is ignored by git. Move them into the vault (or the
OS keychain) when the integration is tightened.
"""

from __future__ import annotations

import os
from pathlib import Path

CONNECTOR_DIR = Path(__file__).resolve().parents[2]


def session_dir() -> Path:
    configured = os.environ.get("HORUS_VKLASS_SESSION_DIR")
    path = Path(configured) if configured else CONNECTOR_DIR / ".session"
    path.mkdir(parents=True, exist_ok=True)
    try:
        path.chmod(0o700)
    except OSError:
        # Windows may refuse chmod; the user's profile ACL is the fallback.
        pass
    return path


def credentials_file() -> Path:
    return session_dir() / "credentials.json"


def settings_file() -> Path:
    return session_dir() / "settings.json"


def session_file() -> Path:
    return session_dir() / "storage_state.json"
