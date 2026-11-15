"""Small, atomic JSON files for settings, the fingerprint and session markers."""

from __future__ import annotations

import json
import os
import shutil
import tempfile
import time
from pathlib import Path
from typing import Any

from .paths import (
    fingerprint_file,
    profile_dir,
    session_marker,
    settings_file,
    signin_state_file,
)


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


def load_settings() -> dict[str, str]:
    return {str(k): str(v) for k, v in _read(settings_file()).items()}


def save_settings(settings: dict[str, str]) -> None:
    _write(settings_file(), settings)


def load_fingerprint() -> dict[str, Any] | None:
    data = _read(fingerprint_file())
    return data or None


def save_fingerprint(fingerprint: dict[str, Any]) -> None:
    _write(fingerprint_file(), fingerprint)


def load_signin() -> dict[str, Any]:
    return _read(signin_state_file())


def save_signin(state: dict[str, Any]) -> None:
    _write(signin_state_file(), state)


def load_marker() -> dict[str, Any] | None:
    data = _read(session_marker())
    return data or None


def save_marker(marker: dict[str, Any]) -> None:
    _write(session_marker(), marker)


def clear_marker() -> None:
    try:
        session_marker().unlink()
    except FileNotFoundError:
        pass


def remove_profile(retries: int = 8, delay: float = 0.25) -> None:
    """Delete the browser profile, tolerating Windows file-lock lag."""
    path = profile_dir()
    last: OSError | None = None
    for attempt in range(retries):
        if not path.exists():
            return
        try:
            shutil.rmtree(path)
            return
        except FileNotFoundError:
            return
        except OSError as error:
            last = error
            time.sleep(delay * (attempt + 1))
    if last is not None:
        raise last
