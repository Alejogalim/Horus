"""Where the connector keeps its own state.

Only the browser session lives here. The username and password are held in
memory by Horus and never written by the connector; the session folder sits in
Horus's private data folder, outside every backup.

Without `HORUS_VKLASS_SESSION_DIR` (which Horus always sets for the real
connector), development runs fall back to a folder in the user's data
directory, never inside the repository.
"""

from __future__ import annotations

import os
from pathlib import Path

CONNECTOR_DIR = Path(__file__).resolve().parents[2]


def session_dir() -> Path:
    configured = os.environ.get("HORUS_VKLASS_SESSION_DIR")
    if configured:
        path = Path(configured)
    else:
        path = Path.home() / ".local" / "share" / "horus-vklass-dev" / "session"
    path.mkdir(parents=True, exist_ok=True)
    try:
        path.chmod(0o700)
    except OSError:
        # Windows may refuse chmod; the user's profile ACL is the fallback.
        pass
    return path


def settings_file() -> Path:
    return session_dir() / "settings.json"


def session_file() -> Path:
    return session_dir() / "storage_state.json"
