"""Small, atomic JSON files for settings and the browser session.

Credentials are never stored here: Horus keeps the username and password in
memory and only ever hands them to `configure`.
"""

from __future__ import annotations

import json
import os
import tempfile
from pathlib import Path
from typing import Any

from .paths import session_dir, session_file, settings_file


def _read(path: Path) -> dict[str, Any]:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def _write(path: Path, data: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=path.name, dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(data, handle, ensure_ascii=False, indent=2)
            handle.flush()
            os.fsync(handle.fileno())
        try:
            os.chmod(temporary, 0o600)
        except OSError:
            pass
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def remove_legacy_credentials() -> None:
    """Delete a `credentials.json` left by an older connector build."""
    try:
        (session_dir() / "credentials.json").unlink()
    except FileNotFoundError:
        pass


def load_settings() -> dict[str, str]:
    return {str(k): str(v) for k, v in _read(settings_file()).items()}


def save_settings(settings: dict[str, str]) -> None:
    _write(settings_file(), settings)


def load_session() -> dict[str, Any] | None:
    data = _read(session_file())
    return data or None


def save_session(state: dict[str, Any]) -> None:
    _write(session_file(), state)


def clear_session() -> None:
    try:
        session_file().unlink()
    except FileNotFoundError:
        pass
