"""Where the Google connector keeps its own state.

The browser profile is a bearer token. It lives under `.session/`, which is
git-ignored, and is never written to the Horus vault, logs or backups.
"""

from __future__ import annotations

import os
from pathlib import Path

CONNECTOR_DIR = Path(__file__).resolve().parents[2]


def session_dir() -> Path:
    configured = os.environ.get("HORUS_GOOGLE_SESSION_DIR")
    path = Path(configured) if configured else CONNECTOR_DIR / ".session"
    path.mkdir(parents=True, exist_ok=True)
    try:
        path.chmod(0o700)
    except OSError:
        # Windows may refuse chmod; the user's profile ACL is the fallback.
        pass
    return path


def profile_dir() -> Path:
    return session_dir() / "profile"


def settings_file() -> Path:
    return session_dir() / "settings.json"


def fingerprint_file() -> Path:
    return session_dir() / "fingerprint.json"


def signin_state_file() -> Path:
    return session_dir() / "signin.json"


def session_marker() -> Path:
    return session_dir() / "signed_in.json"
