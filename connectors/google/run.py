#!/usr/bin/env python3
"""Entry point for the Google MCP connector.

Horus starts this with the venv's Python. The connector speaks MCP over stdio;
stdout is the protocol channel, so log only to stderr.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "src"))

from google_connector.server import main  # noqa: E402

if __name__ == "__main__":
    main()
